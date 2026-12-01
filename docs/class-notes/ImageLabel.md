Draws an image.

Images load in the background. Nothing is drawn for the image until `IsLoaded` is true. The background still draws, so set `BackgroundTransparency` to 1 for a bare image. A [UICorner](UICorner.md) rounds the image too.

## Properties

### Image

The image file from the assets folder. Set it with `AssetService:GetAsset`.

### ImageColor3

Tint multiplied with the image.

### ImageTransparency

0 is opaque, 1 is invisible.

### ImageRectOffset

Top-left corner of the part of the image to show, in image pixels.

### ImageRectSize

Size of the part of the image to show, in image pixels. `(0, 0)` shows the whole image.

### ResampleMode

`Default` filters smoothly. `Pixelated` keeps hard pixels, for pixel art.

### ScaleType

How the image fills the label (see below).

| Value | Effect |
| --- | --- |
| `Stretch` | Fill the label. The image may be squashed. |
| `Fit` | Show the whole image at its own shape, centered. Empty space is left on two sides. |
| `Crop` | Fill the label at the image's own shape, cutting off the edges of the image. |
| `Slice` | 9-slice: corners keep their size, edges and center stretch. Set `SliceCenter`. |
| `Tile` | Repeat the image. Set `TileSize`. |

### SliceCenter

For `Slice`: the center area of the image, in image pixels. Everything outside it is the border.

### SliceScale

For `Slice`: the largest scale the corner pieces may take (0.01 to 100).

### TileSize

For `Tile`: size of one tile, relative to the label. The width sets the tile scale; the height follows the image's shape.

### IsLoaded

True once the image has loaded and is shown.

## Methods

### ToEditable [yields]

Returns a new, unparented [EditableImage](EditableImage.md) with the label's properties and its image's pixels. It yields while the image file loads. See [Editable images](../editable.md#imagelabeltoeditable-and-textlabeltoeditable).

## Sprite sheets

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

## 9-slice panels

```lua
panel.Image = assets:GetAsset("ui/panel.png")
panel.ScaleType = Enum.ScaleType.Slice
panel.SliceCenter = Rect.new(12, 12, 52, 52)
```
