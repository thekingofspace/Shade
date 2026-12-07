# ImageLabel

Draws an image.

- **Inherits:** [BaseInstance](BaseInstance.md) › [GuiBase2d](GuiBase2d.md) › [GuiObject](GuiObject.md) › **ImageLabel**
- **Inherited by:** [EditableImage](EditableImage.md)
- **Creatable:** `Instance.new("ImageLabel")`. Studio's Insert menu lists it under GUI.

Images load in the background. Nothing is drawn for the image until `IsLoaded` is true. The background still draws, so set `BackgroundTransparency` to 1 for a bare image. A [UICorner](UICorner.md) rounds the image too.

Also has everything from [GuiObject](GuiObject.md): the properties, methods and events of GuiObject and the classes above it work on ImageLabel too. They are listed on those pages and not repeated here. ImageLabel adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Image | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | The image file from the assets folder. Set it with `AssetService:GetAsset`. |
| ImageColor3 | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Tint multiplied with the image. |
| ImageTransparency | `number` | `0` | 0 is opaque, 1 is invisible. |
| ImageRectOffset | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Top-left corner of the part of the image to show, in image pixels. |
| ImageRectSize | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Size of the part of the image to show, in image pixels. `(0, 0)` shows the whole image. |
| ResampleMode | [Enum.ResamplerMode](../enums.md#resamplermode) | `Enum.ResamplerMode.Default` | `Default` filters smoothly. `Pixelated` keeps hard pixels, for pixel art. |
| ScaleType | [Enum.ScaleType](../enums.md#scaletype) | `Enum.ScaleType.Stretch` | How the image fills the label (see below). [More](#scaletype) |
| SliceCenter | [Rect](../datatypes.md#rect) | `Rect.new(0, 0, 0, 0)` | For `Slice`: the center area of the image, in image pixels. Everything outside it is the border. |
| SliceScale | `number` | `1` | For `Slice`: the largest scale the corner pieces may take (0.01 to 100). |
| TileSize | [UDim2](../datatypes.md#udim2) | `UDim2.new(1, 0, 1, 0)` | For `Tile`: size of one tile, relative to the label. The width sets the tile scale; the height follows the image's shape. |
| IsLoaded | `boolean` | `false` | True once the image has loaded and is shown. *Read only.* *Not saved.* |

### ScaleType

How the image fills the label (see below).

| Value | Effect |
| --- | --- |
| `Stretch` | Fill the label. The image may be squashed. |
| `Fit` | Show the whole image at its own shape, centered. Empty space is left on two sides. |
| `Crop` | Fill the label at the image's own shape, cutting off the edges of the image. |
| `Slice` | 9-slice: corners keep their size, edges and center stretch. Set `SliceCenter`. |
| `Tile` | Repeat the image. Set `TileSize`. |

## Methods

| Method | Description |
| --- | --- |
| [ToEditable](#toeditable)`(): EditableImage` | *Yields.* Returns a new, unparented [EditableImage](EditableImage.md) with the label's properties and its image's pixels. |

### ToEditable

```lua
ImageLabel:ToEditable(): EditableImage
```

*Yields.*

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

## Inherited defaults

These inherited properties start with a different value on ImageLabel than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Active | [GuiObject](GuiObject.md) | `false` |
| BackgroundColor3 | [GuiObject](GuiObject.md) | `Color3.fromRGB(255, 255, 255)` |
| ClipsDescendants | [GuiObject](GuiObject.md) | `false` |

## Example

```lua
local imageLabel = Instance.new("ImageLabel")
```

## See also

- [GUI objects › ImageLabel](../gui-objects.md#imagelabel)
