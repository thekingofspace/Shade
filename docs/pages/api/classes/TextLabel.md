# TextLabel

Draws text.

- **Inherits:** [BaseInstance](BaseInstance.md) › [GuiBase2d](GuiBase2d.md) › [GuiObject](GuiObject.md) › **TextLabel**
- **Creatable:** `Instance.new("TextLabel")`. Studio's Insert menu lists it under GUI.

A new TextLabel has `Text` set to `"Label"` and `Size` set to `UDim2.fromOffset(200, 50)`.

Text is placed inside the label's [UIPadding](UIPadding.md).

Also has everything from [GuiObject](GuiObject.md): the properties, methods and events of GuiObject and the classes above it work on TextLabel too. They are listed on those pages and not repeated here. TextLabel adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Text | `string` | `"Label"` | The text to show. Use `\n` for a line break. |
| FontFace | [AssetRef](../datatypes.md#assetref)`?` (Font) | `nil` | A `.ttf`, `.otf` or `.ttc` font from the assets folder. When nil, the bundled Noto Sans is used. |
| FontWeight | [Enum.FontWeight](../enums.md#fontweight) | `Enum.FontWeight.Regular` | Font weight. With the default font, `SemiBold` and heavier use Noto Sans Bold. |
| FontStyle | [Enum.FontStyle](../enums.md#fontstyle) | `Enum.FontStyle.Normal` | `Normal` or `Italic`. |
| LineHeight | `number` | `1` | Line spacing multiplier (0.1 to 10). |
| MaxVisibleGraphemes | `number` | `-1` | Show only the first N characters. -1 shows all. Rich text tags are not counted. |
| RichText | `boolean` | `false` | Read tags in `Text` (see below). |
| TextColor3 | [Color3](../datatypes.md#color3) | `Color3.fromRGB(0, 0, 0)` | Text color. |
| TextScaled | `boolean` | `false` | Pick the largest text size that fits the label. `TextSize` is then ignored. [More](#textscaled) |
| TextSize | `number` | `14` | Text size in pixels (1 to 1000). Multiplied by any [UIScale](UIScale.md). |
| TextStrokeColor3 | [Color3](../datatypes.md#color3) | `Color3.fromRGB(0, 0, 0)` | Color of the 1 pixel text outline. |
| TextStrokeTransparency | `number` | `1` | Outline transparency. 1 (the default) draws no outline. |
| TextTransparency | `number` | `0` | 0 is opaque, 1 is invisible. |
| TextTruncate | [Enum.TextTruncate](../enums.md#texttruncate) | `Enum.TextTruncate.None` | What to do when text is too wide. `AtEnd` cuts at the last whole word and adds `...`. `SplitWord` cuts mid-word and adds `...`. Only works when `TextWrapped` and `TextScaled` are false. |
| TextWrapped | `boolean` | `false` | Wrap long lines at word boundaries. |
| TextXAlignment | [Enum.TextXAlignment](../enums.md#textxalignment) | `Enum.TextXAlignment.Center` | `Left`, `Center` or `Right`. |
| TextYAlignment | [Enum.TextYAlignment](../enums.md#textyalignment) | `Enum.TextYAlignment.Center` | `Top`, `Center` or `Bottom`. |
| TextBounds | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Size of the drawn text in pixels. *Read only.* *Not saved.* |
| TextFits | `boolean` | `true` | True when the drawn text fits inside the label. *Read only.* *Not saved.* |
| ContentText | `string` | `"Label"` | `Text` with rich text tags removed. Same as `Text` when `RichText` is off. *Read only.* *Not saved.* |

### TextScaled

Pick the largest text size that fits the label. `TextSize` is then ignored.

`TextScaled` searches for the largest size that fits, from 1 to 100 pixels. A [UITextSizeConstraint](UITextSizeConstraint.md) changes those limits. The text is measured after it is drawn, so the size settles over a few frames after the text or label size changes. With `TextWrapped` on, the search also wraps lines.

`TextBounds` and `TextFits` are measured the same way and update one frame after a change. A label with `AutomaticSize` grows to `TextBounds` plus its padding.

## Methods

| Method | Description |
| --- | --- |
| [ToEditable](#toeditable)`(): EditableImage` | Draws the label's background and text into a new, unparented [EditableImage](EditableImage.md) at the label's current on-screen size. |

### ToEditable

```lua
TextLabel:ToEditable(): EditableImage
```

Draws the label's background and text into a new, unparented [EditableImage](EditableImage.md) at the label's current on-screen size. Use it to turn text into pixels you can paint on. See [Editable images](../editable.md#imagelabeltoeditable-and-textlabeltoeditable).

## Fonts

Without a `FontFace`, text uses the bundled Noto Sans in regular, bold, italic and bold italic. `FontWeight` of `SemiBold` or heavier picks bold, `FontStyle` `Italic` picks italic, and rich text `<b>` and `<i>` do the same per run.

A `FontFace` loads in the background. Noto Sans is shown until it is ready, or if the file can't be read. The one font file is used for all text in the label.

```lua
local assets = game:GetService("AssetService")
title.FontFace = assets:GetAsset("fonts/Display.ttf")
title.FontWeight = Enum.FontWeight.Bold
```

## Rich text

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

## Text strokes

`TextStrokeTransparency` below 1 draws a 1 pixel outline in `TextStrokeColor3`. For a thicker or colored outline, add a [UIStroke](UIStroke.md) with `ApplyStrokeMode` set to `Contextual`: on a TextLabel it outlines the text with its own `Thickness`, `Color` and `Transparency`. With `ApplyStrokeMode` set to `Border` the stroke goes around the label's box instead.

## Typewriter effect

```lua
local message = "Welcome to the island."
label.Text = message
for count = 0, #message do
	label.MaxVisibleGraphemes = count
	task.wait(0.03)
end
```

## Inherited defaults

These inherited properties start with a different value on TextLabel than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Active | [GuiObject](GuiObject.md) | `false` |
| BackgroundColor3 | [GuiObject](GuiObject.md) | `Color3.fromRGB(255, 255, 255)` |
| BackgroundTransparency | [GuiObject](GuiObject.md) | `0` |
| ClipsDescendants | [GuiObject](GuiObject.md) | `false` |
| Size | [GuiObject](GuiObject.md) | `UDim2.new(0, 200, 0, 50)` |

## Example

```lua
local hud = Instance.new("ScreenGui")
hud.Parent = game:GetService("GameUI")

local score = Instance.new("TextLabel")
score.AnchorPoint = Vector2.new(0.5, 0)
score.Position = UDim2.new(0.5, 0, 0, 16)
score.Size = UDim2.fromOffset(240, 40)
score.BackgroundTransparency = 1
score.TextColor3 = Color3.fromRGB(255, 255, 255)
score.TextSize = 28
score.FontWeight = Enum.FontWeight.Bold
score.Text = "Score: 0"
score.Parent = hud
```

## See also

- [GUI objects › TextLabel](../gui-objects.md#textlabel)
