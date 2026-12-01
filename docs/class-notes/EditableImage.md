An [ImageLabel](ImageLabel.md) whose pixels you draw from Luau.

Inherits from ImageLabel, so `ScaleType`, `ImageColor3`, `ImageTransparency`, `ResampleMode` and the GuiObject properties work as usual. The background is transparent by default.

Positions are in pixels from the top-left corner. `transparency` arguments go from 0 (solid) to 1 (invisible). `combineType` is an [Enum.ImageCombineType](../enums.md#imagecombinetype): `BlendSourceOver` (default) blends on top, `Overwrite` replaces pixels, `Add` brightens and `Multiply` darkens.

## Properties

### Resolution

Size of the pixel buffer. Setting it resizes, like `Resize`. Up to 4096 on each side.

## Methods

### DrawRectangle

Filled rectangle.

### DrawCircle

Filled, smooth-edged circle.

### DrawLine

Line with round ends. Thickness defaults to 1.

### DrawImage

Copies another EditableImage onto this one.

### DrawText

Draws text in the built-in font. `\n` starts a new line. `textSize` is capped at 1024. Returns the size of the text.

### Fill

Sets every pixel.

### Clear

Makes every pixel transparent.

### GetPixel

Color and transparency of one pixel.

### SetPixel

Sets one pixel.

### ReadPixelsBuffer

RGBA bytes of an area, 4 per pixel, row by row.

### WritePixelsBuffer

Writes RGBA bytes into an area.

### Resize

Changes the resolution. Pixels that still fit are kept.

### ToImage

A plain ImageLabel showing a copy of the pixels. Not parented.

## ImageLabel:ToEditable and TextLabel:ToEditable

`ImageLabel:ToEditable(): EditableImage` returns an EditableImage with the label's properties and its image's pixels. It yields while the image file loads.

`TextLabel:ToEditable(): EditableImage` draws the label's background and text into a new EditableImage at the label's current on-screen size. Use it to turn text into pixels you can paint on.

Both return unparented images.

## Example

```lua
local canvas = Instance.new("EditableImage")
canvas.Size = UDim2.fromOffset(320, 200)
canvas:Resize(Vector2.new(320, 200))
canvas:Fill(Color3.fromRGB(20, 24, 32))
canvas:DrawRectangle(Vector2.new(16, 16), Vector2.new(90, 60), Color3.fromRGB(230, 80, 70))
canvas:DrawCircle(Vector2.new(170, 50), 34, Color3.fromRGB(80, 190, 255), 0.2)
canvas:DrawLine(Vector2.new(16, 110), Vector2.new(300, 90), Color3.fromRGB(255, 220, 90), 0, nil, 4)
canvas:DrawText("Score: 120", Vector2.new(16, 130), 28, Color3.new(1, 1, 1), 0, true)
canvas.Parent = game:GetService("GameUI").HUD
```

```lua
local pixels = canvas:ReadPixelsBuffer(Vector2.new(0, 0), Vector2.new(4, 4))
for index = 0, buffer.len(pixels) - 1, 4 do
	buffer.writeu8(pixels, index, 255 - buffer.readu8(pixels, index))
end
canvas:WritePixelsBuffer(Vector2.new(0, 0), Vector2.new(4, 4), pixels)
```
