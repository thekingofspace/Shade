# GUI objects

GUI objects are the visible pieces of a GUI: frames, text, images, videos, scroll areas, groups and 3D views. Read [GUI](gui.md) first for layers, `UDim2` sizing, `AnchorPoint` and draw order.

A GUI object is drawn when it sits directly under a layer or under another GUI object. Add [GUI modifiers](gui-modifiers.md) as children to round corners, add strokes, lay out children or take input.

## GuiObject

The abstract base of every visible GUI object. Inherits from [GuiBase2d](gui.md#guibase2d). Frame, TextLabel, ImageLabel, ScrollingFrame, CanvasGroup, ViewportFrame and VideoFrame all share these properties.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Active | boolean | `false` | Stored for compatibility. The engine does not use it. Use a [UISink](gui-modifiers.md#uisink) to make an object interactive. |
| AnchorPoint | [Vector2](datatypes.md#vector2) | `Vector2.new(0, 0)` | The point of the object placed at `Position`, as a fraction of its size. `(0.5, 0.5)` is the center. |
| AutomaticSize | [Enum.AutomaticSize](enums.md#automaticsize) | `None` | Grow on `X`, `Y` or `XY` to fit the content. A TextLabel grows to fit its text; other objects grow to fit their visible children and padding. `Size` is the minimum. |
| BackgroundColor3 | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Background color. |
| BackgroundTransparency | number | `0` | 0 is opaque, 1 is invisible (0 to 1). |
| BorderColor3 | [Color3](datatypes.md#color3) | `Color3.fromRGB(27, 42, 53)` | Border color. The border uses `BackgroundTransparency`. |
| BorderMode | [Enum.BorderMode](enums.md#bordermode) | `Outline` | Where the border sits: `Outline` outside the edge, `Middle` centered on it, `Inset` inside. |
| BorderSizePixel | number | `0` | Border width in pixels (0 to 1000). 0 draws no border. A [UIStroke](gui-modifiers.md#uistroke) on the object replaces the border. |
| ClipsDescendants | boolean | `false` | Cut children off at this object's edges, for drawing and for clicks. |
| LayoutOrder | number | `0` | Sort key used by [UIListLayout](gui-modifiers.md#uilistlayout) and [UIGridLayout](gui-modifiers.md#uigridlayout) when their `SortOrder` is `LayoutOrder`. Lower comes first. |
| Position | [UDim2](datatypes.md#udim2) | `UDim2.new(0, 0, 0, 0)` | Position inside the parent. Ignored when the parent has a list or grid layout. |
| Rotation | number | `0` | Rotation in degrees around the object's center. |
| Size | [UDim2](datatypes.md#udim2) | `UDim2.fromOffset(100, 100)` | Size. Scale is a fraction of the parent's size, offset is pixels. |
| SizeConstraint | [Enum.SizeConstraint](enums.md#sizeconstraint) | `RelativeXY` | Which parent axis the `Scale` parts use. `RelativeXX` uses the parent's width for both, `RelativeYY` uses its height for both. Use it for squares. |
| Visible | boolean | `true` | When false, the object and all its descendants are hidden, take no clicks and are skipped by layouts. |
| ZIndex | number | `1` | Draw order. Higher draws on top. See [ZIndexBehavior](gui.md#draw-order-zindex-and-zindexbehavior). |

Children of a GuiObject are laid out inside the area left after its [UIPadding](gui-modifiers.md#uipadding). A [Shadable](world.md#shadable) child draws its shader over the object, with the object's rounded corners.

GuiObject has no methods or events of its own. Input events come from a [UISink](gui-modifiers.md#uisink) child.

## Frame

A plain rectangle. Inherits from [GuiObject](#guiobject). Use it for panels, backgrounds, bars and as a container for other objects.

Frame has no properties of its own. Its default `Size` is `UDim2.fromOffset(100, 100)`.

```lua
local bar = Instance.new("Frame")
bar.Size = UDim2.new(1, -20, 0, 8)
bar.Position = UDim2.new(0, 10, 1, -18)
bar.BackgroundColor3 = Color3.fromRGB(80, 200, 120)
bar.BorderSizePixel = 0
bar.Parent = screen
```

## TextLabel

Draws text. Inherits from [GuiObject](#guiobject). A new TextLabel has `Text` set to `"Label"` and `Size` set to `UDim2.fromOffset(200, 50)`.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Text | string | `"Label"` | The text to show. Use `\n` for a line break. |
| FontFace | [AssetRef](datatypes.md#assetref) | `nil` | A `.ttf`, `.otf` or `.ttc` font from the assets folder. When nil, the bundled Noto Sans is used. |
| FontWeight | [Enum.FontWeight](enums.md#fontweight) | `Regular` | Font weight. With the default font, `SemiBold` and heavier use Noto Sans Bold. |
| FontStyle | [Enum.FontStyle](enums.md#fontstyle) | `Normal` | `Normal` or `Italic`. |
| LineHeight | number | `1` | Line spacing multiplier (0.1 to 10). |
| MaxVisibleGraphemes | number | `-1` | Show only the first N characters. -1 shows all. Rich text tags are not counted. |
| RichText | boolean | `false` | Read tags in `Text` (see below). |
| TextColor3 | [Color3](datatypes.md#color3) | `Color3.new(0, 0, 0)` | Text color. |
| TextScaled | boolean | `false` | Pick the largest text size that fits the label. `TextSize` is then ignored. |
| TextSize | number | `14` | Text size in pixels (1 to 1000). Multiplied by any [UIScale](gui-modifiers.md#uiscale). |
| TextStrokeColor3 | [Color3](datatypes.md#color3) | `Color3.new(0, 0, 0)` | Color of the 1 pixel text outline. |
| TextStrokeTransparency | number | `1` | Outline transparency. 1 (the default) draws no outline. |
| TextTransparency | number | `0` | 0 is opaque, 1 is invisible. |
| TextTruncate | [Enum.TextTruncate](enums.md#texttruncate) | `None` | What to do when text is too wide. `AtEnd` cuts at the last whole word and adds `...`. `SplitWord` cuts mid-word and adds `...`. Only works when `TextWrapped` and `TextScaled` are false. |
| TextWrapped | boolean | `false` | Wrap long lines at word boundaries. |
| TextXAlignment | [Enum.TextXAlignment](enums.md#textxalignment) | `Center` | `Left`, `Center` or `Right`. |
| TextYAlignment | [Enum.TextYAlignment](enums.md#textyalignment) | `Center` | `Top`, `Center` or `Bottom`. |
| TextBounds | [Vector2](datatypes.md#vector2) | `Vector2.new(0, 0)` | Read only. Size of the drawn text in pixels. |
| TextFits | boolean | `true` | Read only. True when the drawn text fits inside the label. |
| ContentText | string | `""` | Read only. `Text` with rich text tags removed. Same as `Text` when `RichText` is off. |

Text is placed inside the label's [UIPadding](gui-modifiers.md#uipadding).

### Fonts

Without a `FontFace`, text uses the bundled Noto Sans in regular, bold, italic and bold italic. `FontWeight` of `SemiBold` or heavier picks bold, `FontStyle` `Italic` picks italic, and rich text `<b>` and `<i>` do the same per run.

A `FontFace` loads in the background. Noto Sans is shown until it is ready, or if the file can't be read. The one font file is used for all text in the label.

```lua
local assets = game:GetService("AssetService")
title.FontFace = assets:GetAsset("fonts/Display.ttf")
title.FontWeight = Enum.FontWeight.Bold
```

### Rich text

With `RichText` on, these tags work in `Text`:

| Tag | Effect |
| --- | --- |
| `<b>...</b>` | Bold |
| `<i>...</i>` | Italic |
| `<u>...</u>` | Underline |
| `<s>...</s>` | Strikethrough |
| `<uppercase>...</uppercase>` or `<uc>...</uc>` | Upper case |
| `<font color="#ff8800">` or `<font color="rgb(255,136,0)">` | Text color |
| `<font size="24">` | Text size in pixels |
| `<font transparency="0.5">` | Text transparency (0 to 1) |
| `<font weight="bold">` | Bold for `bold`, `semibold`, `extrabold`, `heavy`, `black` or a number of 600 and up |
| `<br/>` | Line break |

Tags can be nested and combined, like `<font color="#ff0000" size="20">`. Unknown tags are shown as plain text. Write `&lt;`, `&gt;`, `&quot;`, `&apos;` and `&amp;` for `<`, `>`, `"`, `'` and `&`.

```lua
label.RichText = true
label.Text = 'Score: <b><font color="#ffd400">1200</font></b><br/><i>new record</i>'
print(label.ContentText)
```

### TextScaled

`TextScaled` searches for the largest size that fits, from 1 to 100 pixels. A [UITextSizeConstraint](gui-modifiers.md#uitextsizeconstraint) changes those limits. The text is measured after it is drawn, so the size settles over a few frames after the text or label size changes. With `TextWrapped` on, the search also wraps lines.

`TextBounds` and `TextFits` are measured the same way and update one frame after a change. A label with `AutomaticSize` grows to `TextBounds` plus its padding.

### Text strokes

`TextStrokeTransparency` below 1 draws a 1 pixel outline in `TextStrokeColor3`. For a thicker or colored outline, add a [UIStroke](gui-modifiers.md#uistroke) with `ApplyStrokeMode` set to `Contextual`: on a TextLabel it outlines the text with its own `Thickness`, `Color` and `Transparency`. With `ApplyStrokeMode` set to `Border` the stroke goes around the label's box instead.

### Typewriter effect

```lua
local message = "Welcome to the island."
label.Text = message
for count = 0, #message do
	label.MaxVisibleGraphemes = count
	task.wait(0.03)
end
```

## ImageLabel

Draws an image. Inherits from [GuiObject](#guiobject).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Image | [AssetRef](datatypes.md#assetref) | `nil` | The image file from the assets folder. Set it with `AssetService:GetAsset`. |
| ImageColor3 | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Tint multiplied with the image. |
| ImageTransparency | number | `0` | 0 is opaque, 1 is invisible. |
| ImageRectOffset | [Vector2](datatypes.md#vector2) | `Vector2.new(0, 0)` | Top-left corner of the part of the image to show, in image pixels. |
| ImageRectSize | [Vector2](datatypes.md#vector2) | `Vector2.new(0, 0)` | Size of the part of the image to show, in image pixels. `(0, 0)` shows the whole image. |
| ResampleMode | [Enum.ResamplerMode](enums.md#resamplermode) | `Default` | `Default` filters smoothly. `Pixelated` keeps hard pixels, for pixel art. |
| ScaleType | [Enum.ScaleType](enums.md#scaletype) | `Stretch` | How the image fills the label (see below). |
| SliceCenter | [Rect](datatypes.md#rect) | `Rect.new(0, 0, 0, 0)` | For `Slice`: the center area of the image, in image pixels. Everything outside it is the border. |
| SliceScale | number | `1` | For `Slice`: the largest scale the corner pieces may take (0.01 to 100). |
| TileSize | [UDim2](datatypes.md#udim2) | `UDim2.fromScale(1, 1)` | For `Tile`: size of one tile, relative to the label. The width sets the tile scale; the height follows the image's shape. |
| IsLoaded | boolean | `false` | Read only. True once the image has loaded and is shown. |

Images load in the background. Nothing is drawn for the image until `IsLoaded` is true. The background still draws, so set `BackgroundTransparency` to 1 for a bare image. A [UICorner](gui-modifiers.md#uicorner) rounds the image too.

### ScaleType

| Value | Effect |
| --- | --- |
| `Stretch` | Fill the label. The image may be squashed. |
| `Fit` | Show the whole image at its own shape, centered. Empty space is left on two sides. |
| `Crop` | Fill the label at the image's own shape, cutting off the edges of the image. |
| `Slice` | 9-slice: corners keep their size, edges and center stretch. Set `SliceCenter`. |
| `Tile` | Repeat the image. Set `TileSize`. |

### Sprite sheets

`ImageRectOffset` and `ImageRectSize` pick one cell out of a larger image. Change the offset to animate.

```lua
local assets = game:GetService("AssetService")

local icon = Instance.new("ImageLabel")
icon.Size = UDim2.fromOffset(64, 64)
icon.BackgroundTransparency = 1
icon.Image = assets:GetAsset("ui/coin_sheet.png")
icon.ImageRectSize = Vector2.new(32, 32)
icon.ResampleMode = Enum.ResamplerMode.Pixelated
icon.Parent = screen

local frame = 0
while true do
	icon.ImageRectOffset = Vector2.new(frame * 32, 0)
	frame = (frame + 1) % 8
	task.wait(0.1)
end
```

### 9-slice panels

```lua
panel.Image = assets:GetAsset("ui/panel.png")
panel.ScaleType = Enum.ScaleType.Slice
panel.SliceCenter = Rect.new(12, 12, 52, 52)
```

## ScrollingFrame

A frame whose content can be larger than the frame and scrolled. Inherits from [GuiObject](#guiobject). It always clips its children. A new ScrollingFrame has `ClipsDescendants` and `Active` set to true.

Children are laid out on the canvas. `CanvasSize` resolves against the frame's own size, so the default `UDim2.new(0, 0, 2, 0)` is as wide as the frame and twice as tall. Children's `Scale` values resolve against the canvas.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CanvasSize | [UDim2](datatypes.md#udim2) | `UDim2.new(0, 0, 2, 0)` | Size of the scrollable area. Scale is relative to the frame's size. Children are laid out on an area at least as large as the visible window. |
| CanvasPosition | [Vector2](datatypes.md#vector2) | `Vector2.new(0, 0)` | Scroll position in pixels. Set it to scroll from code. It is kept within the canvas each frame. |
| AutomaticCanvasSize | [Enum.AutomaticSize](enums.md#automaticsize) | `None` | Grow the canvas on `X`, `Y` or `XY` to fit the children. |
| ScrollBarImageColor3 | [Color3](datatypes.md#color3) | `Color3.new(0, 0, 0)` | Scroll bar color. |
| ScrollBarImageTransparency | number | `0` | Scroll bar transparency. |
| ScrollBarThickness | number | `12` | Scroll bar width in pixels (0 to 1000). 0 hides the bars. |
| ScrollingDirection | [Enum.ScrollingDirection](enums.md#scrollingdirection) | `XY` | Which axes can scroll: `X`, `Y` or `XY`. |
| ScrollingEnabled | boolean | `true` | When false, the mouse wheel does not scroll it. |
| HorizontalScrollBarInset | [Enum.ScrollBarInset](enums.md#scrollbarinset) | `None` | `None`: the bar covers the content. `ScrollBar`: the window shrinks while the bar shows. `Always`: the window always leaves room for it. |
| VerticalScrollBarInset | [Enum.ScrollBarInset](enums.md#scrollbarinset) | `None` | The same for the vertical bar. |
| VerticalScrollBarPosition | [Enum.VerticalScrollBarPosition](enums.md#verticalscrollbarposition) | `Right` | Put the vertical bar on the `Right` or `Left`. |
| AbsoluteCanvasSize | [Vector2](datatypes.md#vector2) | `Vector2.new(0, 0)` | Read only. Canvas size in pixels. |
| AbsoluteWindowSize | [Vector2](datatypes.md#vector2) | `Vector2.new(0, 0)` | Read only. Visible area in pixels, after scroll bar insets. |

A bar shows only when the canvas is larger than the window on that axis. The mouse wheel scrolls 40 pixels per step. Hold Shift to scroll sideways. If only the X axis can scroll, the wheel scrolls sideways.

While the pointer is over a ScrollingFrame with `ScrollingEnabled`, the mouse wheel and mouse button presses do not reach [UserInputService](services/UserInputService.md).

```lua
local list = Instance.new("ScrollingFrame")
list.Size = UDim2.fromOffset(240, 300)
list.CanvasSize = UDim2.new(0, 0, 0, 0)
list.AutomaticCanvasSize = Enum.AutomaticSize.Y
list.ScrollingDirection = Enum.ScrollingDirection.Y
list.Parent = screen

local layout = Instance.new("UIListLayout")
layout.Padding = UDim.new(0, 4)
layout.Parent = list

for index = 1, 30 do
	local row = Instance.new("TextLabel")
	row.Size = UDim2.new(1, 0, 0, 28)
	row.Text = "Item " .. index
	row.LayoutOrder = index
	row.Parent = list
end
```

## CanvasGroup

A container that tints and fades everything inside it at once. Inherits from [GuiObject](#guiobject). It always clips its children. A new CanvasGroup has `ClipsDescendants` set to true.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| GroupColor3 | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Multiplied with the colors of the group and all its descendants. |
| GroupTransparency | number | `0` | Fades the group and all its descendants together (0 to 1). |

Each element is still drawn on its own, so where two children overlap, both show through when faded.

```lua
local tweens = game:GetService("TweenService")
tweens:Create(menu, 0.3, { GroupTransparency = 1 }):Play()
```

## EffectMedium2D

Draws a volume shader inside a GUI rectangle: smoke, fire or magic in your UI. Inherits from [GuiObject](#guiobject), so it has `Position`, `Size`, `AnchorPoint`, `Rotation`, `ZIndex` and the rest, and follows its parent GUI object like any other element.

It runs the same `fn medium` shaders as the 3D [EffectMedium](world.md#effectmedium) (see [Shaders](../shaders.md#effect-mediums)). The rectangle is the front of a box. The engine looks straight into it, takes `Steps` samples from front to back, and asks the shader for a color and a density at each one. Its background is transparent by default. A [UICorner](gui-modifiers.md#uicorner) rounds it.

Shader sizes are in units, not pixels, so a shader looks the same in 3D and 2D. `UnitSize` is how many pixels one unit is. A 200 by 200 pixel EffectMedium2D with the default `UnitSize` of 20 is a 10 by 10 unit box.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Shader | `AssetRef?` | `nil` | A `.shadcode` shader with `fn medium`. Without one, nothing is drawn. |
| Color | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Passed to the shader as `input.color`. |
| Transparency | number | `0` | Fades the whole effect (0 to 1). |
| Density | number | `1` | Multiplies the density the shader returns (0 to 1000). |
| Steps | number | `32` | Samples per pixel (1 to 256). |
| Depth | number | `0` | Depth of the box in units. 0 uses the shorter side of the rectangle. |
| UnitSize | number | `20` | Pixels per unit. |

It also has `SetParameter`, `GetParameter`, `ClearParameter`, `SetTexture`, `GetTexture` and `ClearTexture`, the same as [Material](world.md#material). `SetTexture(name, image)` fills one of the shader's image parameters with an image `AssetRef` or an EditableImage (see [Image parameters](../shaders.md#image-parameters)). Studio lists the shader's parameters and image slots in the Properties panel.

In `MediumInput`, `position` is in units from the center, with Y up. `world` is the same as `position`, and `direction` always points into the screen.

```lua
local assets = game:GetService("AssetService")
local fire = Instance.new("EffectMedium2D")
fire.Shader = assets:GetAsset("shaders/Fire.shadcode")
fire.Size = UDim2.fromOffset(120, 160)
fire.AnchorPoint = Vector2.new(0.5, 1)
fire.Position = UDim2.fromScale(0.5, 1)
fire.Parent = screen.HealthBar
fire:SetParameter("Heat", 1.5)
```

## ViewportFrame

Shows 3D parts inside a GUI. Inherits from [GuiObject](#guiobject).

Put [BaseParts](world.md#basepart) (or models of parts) inside the ViewportFrame and set `CurrentCamera` to a [Camera](world.md#camera). The frame renders its own descendants with that camera, with one directional light and an ambient light. Parts in Workspace are not shown. Nothing is drawn until `CurrentCamera` is set. The background shows through where no part covers it.

Only ViewportFrames under [GameUI](services/GameUI.md) render.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Ambient | [Color3](datatypes.md#color3) | `Color3.fromRGB(200, 200, 200)` | Ambient light color. |
| LightColor | [Color3](datatypes.md#color3) | `Color3.fromRGB(140, 140, 140)` | Directional light color. |
| LightDirection | [Vector3](datatypes.md#vector3) | `Vector3.new(-1, -1, -1)` | Direction the light shines in. |
| CurrentCamera | [Camera](world.md#camera) | `nil` | The camera to render with. Its `CFrame` and `FieldOfView` are used. |
| ImageColor3 | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Tint multiplied with the rendered image. |
| ImageTransparency | number | `0` | Transparency of the rendered image. |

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

## VideoFrame

Plays a WebM or Matroska video (AV1 with Opus or Vorbis sound) like an image: `ScaleType`, `ImageColor3` and `ImageTransparency` work as on an [ImageLabel](#imagelabel). Inherits from [GuiObject](#guiobject). See [Video](video.md) for the properties, the supported formats and the ffmpeg command that converts other videos.

```lua
local video = Instance.new("VideoFrame")
video.Size = UDim2.fromOffset(640, 360)
video.Video = game:GetService("AssetService"):GetAsset("videos/intro.webm")
video.Parent = screen
video:Play()
```
