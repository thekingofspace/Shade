# EditableImage

An [ImageLabel](ImageLabel.md) whose pixels you draw from Luau.

- **Inherits:** [BaseInstance](BaseInstance.md) › [GuiBase2d](GuiBase2d.md) › [GuiObject](GuiObject.md) › [ImageLabel](ImageLabel.md) › **EditableImage**
- **Creatable:** `Instance.new("EditableImage")`. Studio's Insert menu lists it under GUI.

Inherits from ImageLabel, so `ScaleType`, `ImageColor3`, `ImageTransparency`, `ResampleMode` and the GuiObject properties work as usual. The background is transparent by default.

Positions are in pixels from the top-left corner. `transparency` arguments go from 0 (solid) to 1 (invisible). `combineType` is an [Enum.ImageCombineType](../enums.md#imagecombinetype): `BlendSourceOver` (default) blends on top, `Overwrite` replaces pixels, `Add` brightens and `Multiply` darkens.

Also has everything from [ImageLabel](ImageLabel.md): the properties, methods and events of ImageLabel and the classes above it work on EditableImage too. They are listed on those pages and not repeated here. EditableImage adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Resolution | [Vector2](../datatypes.md#vector2) | `Vector2.new(256, 256)` | Size of the pixel buffer. Setting it resizes, like `Resize`. Up to 4096 on each side. *Not saved.* |

## Methods

| Method | Description |
| --- | --- |
| [DrawRectangle](#drawrectangle)`(position: Vector2, size: Vector2, color: Color3, transparency: number?, combineType: EnumImageCombineType?): ()` | Filled rectangle. |
| [DrawCircle](#drawcircle)`(center: Vector2, radius: number, color: Color3, transparency: number?, combineType: EnumImageCombineType?): ()` | Filled, smooth-edged circle. |
| [DrawLine](#drawline)`(from: Vector2, to: Vector2, color: Color3, transparency: number?, combineType: EnumImageCombineType?, thickness: number?): ()` | Line with round ends. |
| [DrawImage](#drawimage)`(position: Vector2, image: EditableImage, combineType: EnumImageCombineType?): ()` | Copies another EditableImage onto this one. |
| [DrawText](#drawtext)`(text: string, position: Vector2, textSize: number, color: Color3, transparency: number?, bold: boolean?, combineType: EnumImageCombineType?): Vector2` | Draws text in the built-in font. |
| [Fill](#fill)`(color: Color3, transparency: number?): ()` | Sets every pixel. |
| [Clear](#clear)`(): ()` | Makes every pixel transparent. |
| [GetPixel](#getpixel)`(position: Vector2): (Color3, number)` | Color and transparency of one pixel. |
| [SetPixel](#setpixel)`(position: Vector2, color: Color3, transparency: number?): ()` | Sets one pixel. |
| [ReadPixelsBuffer](#readpixelsbuffer)`(position: Vector2, size: Vector2): buffer` | RGBA bytes of an area, 4 per pixel, row by row. |
| [WritePixelsBuffer](#writepixelsbuffer)`(position: Vector2, size: Vector2, pixels: buffer): ()` | Writes RGBA bytes into an area. |
| [Resize](#resize)`(size: Vector2): ()` | Changes the resolution. |
| [ToImage](#toimage)`(): ImageLabel` | A plain ImageLabel showing a copy of the pixels. |

### DrawRectangle

```lua
EditableImage:DrawRectangle(position: Vector2, size: Vector2, color: Color3, transparency: number?, combineType: EnumImageCombineType?): ()
```

Filled rectangle.

### DrawCircle

```lua
EditableImage:DrawCircle(center: Vector2, radius: number, color: Color3, transparency: number?, combineType: EnumImageCombineType?): ()
```

Filled, smooth-edged circle.

### DrawLine

```lua
EditableImage:DrawLine(from: Vector2, to: Vector2, color: Color3, transparency: number?, combineType: EnumImageCombineType?, thickness: number?): ()
```

Line with round ends. Thickness defaults to 1.

### DrawImage

```lua
EditableImage:DrawImage(position: Vector2, image: EditableImage, combineType: EnumImageCombineType?): ()
```

Copies another EditableImage onto this one.

### DrawText

```lua
EditableImage:DrawText(text: string, position: Vector2, textSize: number, color: Color3, transparency: number?, bold: boolean?, combineType: EnumImageCombineType?): Vector2
```

Draws text in the built-in font. `\n` starts a new line. `textSize` is capped at 1024. Returns the size of the text.

### Fill

```lua
EditableImage:Fill(color: Color3, transparency: number?): ()
```

Sets every pixel.

### Clear

```lua
EditableImage:Clear(): ()
```

Makes every pixel transparent.

### GetPixel

```lua
EditableImage:GetPixel(position: Vector2): (Color3, number)
```

Color and transparency of one pixel.

### SetPixel

```lua
EditableImage:SetPixel(position: Vector2, color: Color3, transparency: number?): ()
```

Sets one pixel.

### ReadPixelsBuffer

```lua
EditableImage:ReadPixelsBuffer(position: Vector2, size: Vector2): buffer
```

RGBA bytes of an area, 4 per pixel, row by row.

### WritePixelsBuffer

```lua
EditableImage:WritePixelsBuffer(position: Vector2, size: Vector2, pixels: buffer): ()
```

Writes RGBA bytes into an area.

### Resize

```lua
EditableImage:Resize(size: Vector2): ()
```

Changes the resolution. Pixels that still fit are kept.

### ToImage

```lua
EditableImage:ToImage(): ImageLabel
```

A plain ImageLabel showing a copy of the pixels. Not parented.

## ImageLabel:ToEditable and TextLabel:ToEditable

`ImageLabel:ToEditable(): EditableImage` returns an EditableImage with the label's properties and its image's pixels. It yields while the image file loads.

`TextLabel:ToEditable(): EditableImage` draws the label's background and text into a new EditableImage at the label's current on-screen size. Use it to turn text into pixels you can paint on.

Both return unparented images.

## Inherited defaults

These inherited properties start with a different value on EditableImage than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Active | [GuiObject](GuiObject.md) | `false` |
| BackgroundColor3 | [GuiObject](GuiObject.md) | `Color3.fromRGB(255, 255, 255)` |
| BackgroundTransparency | [GuiObject](GuiObject.md) | `1` |
| ClipsDescendants | [GuiObject](GuiObject.md) | `false` |
| Size | [GuiObject](GuiObject.md) | `UDim2.new(0, 256, 0, 256)` |
| Image | [ImageLabel](ImageLabel.md) | Different for every instance |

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

## See also

- [Editable meshes and images › EditableImage](../editable.md#editableimage)
