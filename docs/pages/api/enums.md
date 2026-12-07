# Enums

An enum is a fixed set of named items, such as the shapes a part can have. Every item is an `EnumItem` with a name and a number. The first section explains how to use them; the rest lists every enum with its items and values.

## Using enums

### Getting an item

Write `Enum.<EnumName>.<ItemName>`.

```lua
local part = Instance.new("Part")
part.Shape = Enum.PartShape.Cylinder
part.Parent = workspace
```

An unknown enum errors with `Name is not a valid member of "Enum"`. An unknown item errors with `Name is not a valid member of "Enum.PartShape"`.

### EnumItem

| Member | Type | Description |
|---|---|---|
| `Name` | string | The item's name, for example `"Cylinder"`. |
| `Value` | number | The item's number, as listed in the tables below. |
| `EnumType` | Enum | The enum the item belongs to. |
| `IsA(enumName: string)` | boolean | True when the item belongs to the enum with that name. |

`tostring(item)` gives the full path, for example `"Enum.PartShape.Cylinder"`. `typeof(item)` is `"EnumItem"`.

Each item is a single object: `Enum.KeyCode.E`, the same item from `GetEnumItems()`, an `InputObject.KeyCode` and a property read all return the same value, so items work as table keys (`bindings[Enum.KeyCode.E]`). Enums are single objects too (`Enum.KeyCode == Enum.KeyCode`).

```lua
local shape = part.Shape
print(shape.Name, shape.Value, shape.EnumType)
print(shape:IsA("PartShape"))
```

### Enum objects

`Enum.PartShape` is an `Enum` object. `typeof` gives `"Enum"` and `tostring` gives its name, `"PartShape"`.

`enum:GetEnumItems(): { EnumItem }` returns every item in the order of the tables below.

```lua
for _, item in Enum.EasingStyle:GetEnumItems() do
	print(item.Name, item.Value)
end
```

The `Enum` global itself also has `Enum:GetEnums()`, which returns every enum. It is not in the type definitions, so luau-lsp does not know about it. `typeof(Enum)` is `"Enums"`.

### Comparing

`==` is true only for the same item of the same enum. Items from different enums are never equal, even with the same value.

An item is never equal to a string or a number. Compare `Name` or `Value` instead.

```lua
if part.Shape == Enum.PartShape.Ball then
	print("a ball")
end

if part.Shape.Name == "Ball" then
	print("also a ball")
end
```

### Using strings and numbers

Enum properties accept the item, its name or its value. Reading the property always gives back the `EnumItem`.

```lua
part.Shape = Enum.PartShape.Ball
part.Shape = "Ball"
part.Shape = 1
print(part.Shape)
```

A wrong name fails with an error ending in `Ball2 is not a valid member of Enum.PartShape`. A wrong number fails with one ending in `5 is not a valid value of Enum.PartShape`.

Function arguments always accept the `EnumItem`. Some functions also accept the name as a string, but `TweenInfo.new` and `TweenService:GetValue` only take items.

### Types

Each enum has an item type named `Enum` plus the enum name, for example `EnumKeyCode` for items of `Enum.KeyCode`. Use it in annotations.

```lua
local function isMovementKey(key: EnumKeyCode): boolean
	return key == Enum.KeyCode.W or key == Enum.KeyCode.A or key == Enum.KeyCode.S or key == Enum.KeyCode.D
end
```

Extensions can add their own enums. They appear under `Enum` and work the same way.

## CameraType

`Enum.CameraType`, item type `EnumCameraType`. Used by `Camera.CameraType`.

| Item | Value |
|---|---|
| `Freecam` | 0 |
| `Scriptable` | 1 |

## LightingTechnology

`Enum.LightingTechnology`, item type `EnumLightingTechnology`. Used by `LightingService.Technology`. See [LightingService](services/LightingService.md).

| Item | Value |
|---|---|
| `Soft` | 0 |
| `Realistic` | 1 |

## StreamMode

`Enum.StreamMode`, item type `EnumStreamMode`. Used by `NetworkStream.Mode` and the `Mode` option of `NetworkingService:CreateStream`, which also accepts the item name as a string. See [NetworkingService](services/NetworkingService.md).

| Item | Value |
|---|---|
| `Bidirectional` | 0 |
| `ClientToServer` | 1 |
| `ServerToClient` | 2 |

## PartShape

`Enum.PartShape`, item type `EnumPartShape`. Used by `Part.Shape`.

| Item | Value |
|---|---|
| `Block` | 0 |
| `Ball` | 1 |
| `Cylinder` | 2 |
| `Wedge` | 3 |

## VoxelShape

`Enum.VoxelShape`, item type `EnumVoxelShape`. Used by `VoxelChunk.Shape`.

| Item | Value |
|---|---|
| `Block` | 0 |
| `Ball` | 1 |
| `Cylinder` | 2 |
| `Wedge` | 3 |
| `Terrain` | 4 |

## BladeStyle

`Enum.BladeStyle`, item type `EnumBladeStyle`. Used by `BladeModifier.Style`.

| Item | Value |
|---|---|
| `Blade` | 0 |
| `Flat` | 1 |
| `Cross` | 2 |

## ImageCombineType

`Enum.ImageCombineType`, item type `EnumImageCombineType`. Used by the EditableImage drawing methods.

| Item | Value |
|---|---|
| `BlendSourceOver` | 0 |
| `Overwrite` | 1 |
| `Add` | 2 |
| `Multiply` | 3 |

## NormalId

`Enum.NormalId`, item type `EnumNormalId`. Used by `Mouse.TargetSurface`, `SpotLight.Face`, `SurfaceLight.Face` and `SurfaceGui.Face`.

| Item | Value |
|---|---|
| `Right` | 0 |
| `Top` | 1 |
| `Back` | 2 |
| `Left` | 3 |
| `Bottom` | 4 |
| `Front` | 5 |

## KeyCode

`Enum.KeyCode`, item type `EnumKeyCode`. Used by `InputObject.KeyCode`, `UserInputService:IsKeyDown` and `UserInputService:IsGamepadButtonDown`. See [UserInputService](services/UserInputService.md).

| Item | Value |
|---|---|
| `Unknown` | 0 |
| `Backspace` | 8 |
| `Tab` | 9 |
| `Return` | 13 |
| `Pause` | 19 |
| `Escape` | 27 |
| `Space` | 32 |
| `Quote` | 39 |
| `Comma` | 44 |
| `Minus` | 45 |
| `Period` | 46 |
| `Slash` | 47 |
| `Zero` | 48 |
| `One` | 49 |
| `Two` | 50 |
| `Three` | 51 |
| `Four` | 52 |
| `Five` | 53 |
| `Six` | 54 |
| `Seven` | 55 |
| `Eight` | 56 |
| `Nine` | 57 |
| `Semicolon` | 59 |
| `Equals` | 61 |
| `LeftBracket` | 91 |
| `BackSlash` | 92 |
| `RightBracket` | 93 |
| `Backquote` | 96 |
| `A` | 97 |
| `B` | 98 |
| `C` | 99 |
| `D` | 100 |
| `E` | 101 |
| `F` | 102 |
| `G` | 103 |
| `H` | 104 |
| `I` | 105 |
| `J` | 106 |
| `K` | 107 |
| `L` | 108 |
| `M` | 109 |
| `N` | 110 |
| `O` | 111 |
| `P` | 112 |
| `Q` | 113 |
| `R` | 114 |
| `S` | 115 |
| `T` | 116 |
| `U` | 117 |
| `V` | 118 |
| `W` | 119 |
| `X` | 120 |
| `Y` | 121 |
| `Z` | 122 |
| `Delete` | 127 |
| `KeypadZero` | 256 |
| `KeypadOne` | 257 |
| `KeypadTwo` | 258 |
| `KeypadThree` | 259 |
| `KeypadFour` | 260 |
| `KeypadFive` | 261 |
| `KeypadSix` | 262 |
| `KeypadSeven` | 263 |
| `KeypadEight` | 264 |
| `KeypadNine` | 265 |
| `KeypadPeriod` | 266 |
| `KeypadDivide` | 267 |
| `KeypadMultiply` | 268 |
| `KeypadMinus` | 269 |
| `KeypadPlus` | 270 |
| `KeypadEnter` | 271 |
| `Up` | 273 |
| `Down` | 274 |
| `Right` | 275 |
| `Left` | 276 |
| `Insert` | 277 |
| `Home` | 278 |
| `End` | 279 |
| `PageUp` | 280 |
| `PageDown` | 281 |
| `F1` | 282 |
| `F2` | 283 |
| `F3` | 284 |
| `F4` | 285 |
| `F5` | 286 |
| `F6` | 287 |
| `F7` | 288 |
| `F8` | 289 |
| `F9` | 290 |
| `F10` | 291 |
| `F11` | 292 |
| `F12` | 293 |
| `NumLock` | 300 |
| `CapsLock` | 301 |
| `ScrollLock` | 302 |
| `RightShift` | 303 |
| `LeftShift` | 304 |
| `RightControl` | 305 |
| `LeftControl` | 306 |
| `RightAlt` | 307 |
| `LeftAlt` | 308 |
| `RightMeta` | 309 |
| `LeftMeta` | 310 |
| `Print` | 316 |
| `Menu` | 319 |
| `ButtonX` | 1000 |
| `ButtonY` | 1001 |
| `ButtonA` | 1002 |
| `ButtonB` | 1003 |
| `ButtonR1` | 1004 |
| `ButtonL1` | 1005 |
| `ButtonR2` | 1006 |
| `ButtonL2` | 1007 |
| `ButtonR3` | 1008 |
| `ButtonL3` | 1009 |
| `ButtonStart` | 1010 |
| `ButtonSelect` | 1011 |
| `DPadLeft` | 1012 |
| `DPadRight` | 1013 |
| `DPadUp` | 1014 |
| `DPadDown` | 1015 |
| `Thumbstick1` | 1016 |
| `Thumbstick2` | 1017 |

## UserInputType

`Enum.UserInputType`, item type `EnumUserInputType`. Used by `InputObject.UserInputType`, `UserInputService:IsMouseButtonPressed`, `UserInputService:GetLastInputType`, the gamepad functions and the `GamepadConnected` and `GamepadDisconnected` signals. `Gamepad1` to `Gamepad8` name the gamepads. See [UserInputService](services/UserInputService.md).

| Item | Value |
|---|---|
| `MouseButton1` | 0 |
| `MouseButton2` | 1 |
| `MouseButton3` | 2 |
| `MouseWheel` | 3 |
| `MouseMovement` | 4 |
| `Touch` | 7 |
| `Keyboard` | 8 |
| `Focus` | 9 |
| `Gamepad1` | 12 |
| `Gamepad2` | 13 |
| `Gamepad3` | 14 |
| `Gamepad4` | 15 |
| `Gamepad5` | 16 |
| `Gamepad6` | 17 |
| `Gamepad7` | 18 |
| `Gamepad8` | 19 |
| `TextInput` | 20 |
| `None` | 22 |

## UserInputState

`Enum.UserInputState`, item type `EnumUserInputState`. Used by `InputObject.UserInputState`.

| Item | Value |
|---|---|
| `Begin` | 0 |
| `Change` | 1 |
| `End` | 2 |
| `Cancel` | 3 |
| `None` | 4 |

## MouseBehavior

`Enum.MouseBehavior`, item type `EnumMouseBehavior`. Used by `UserInputService.MouseBehavior`. See [UserInputService](services/UserInputService.md).

| Item | Value |
|---|---|
| `Default` | 0 |
| `LockCenter` | 1 |
| `LockCurrentPosition` | 2 |

## CursorType

`Enum.CursorType`, item type `EnumCursorType`. The system mouse cursor. Used by `UserInputService.MouseCursor`, `UISink.HoverCursor` and `InputSinkDetector.HoverCursor`. See [UserInputService](services/UserInputService.md#mouse-cursor). How each cursor looks depends on the operating system and cursor theme; a theme that lacks one shows its closest match or the arrow.

| Item | Value | Description |
|---|---|---|
| `Default` | 0 | No choice: a UISink or InputSinkDetector with `Default` doesn't change the cursor, and `UserInputService.MouseCursor = Default` shows the system arrow. |
| `Arrow` | 1 | The system arrow, chosen explicitly (overrides the global cursor while hovered). |
| `Pointer` | 2 | The pointing hand (finger) used for links and buttons. |
| `Text` | 3 | The text I-beam. |
| `VerticalText` | 4 | The I-beam for vertical text. |
| `Crosshair` | 5 | A crosshair. |
| `Move` | 6 | Something can be moved. |
| `Grab` | 7 | An open hand: something can be grabbed. |
| `Grabbing` | 8 | A closed hand: something is being dragged. |
| `Wait` | 9 | Busy; the user should wait. |
| `Progress` | 10 | Busy in the background; the user can still interact. |
| `NotAllowed` | 11 | The action is not allowed. |
| `NoDrop` | 12 | The item can't be dropped here. |
| `Help` | 13 | Help is available. |
| `ContextMenu` | 14 | A context menu is available. |
| `Cell` | 15 | A table cell can be selected. |
| `Alias` | 16 | A shortcut or alias will be created. |
| `Copy` | 17 | Something will be copied. |
| `AllScroll` | 18 | Scrolling in any direction. |
| `ZoomIn` | 19 | Zoom in. |
| `ZoomOut` | 20 | Zoom out. |
| `EResize` | 21 | Resize the right edge. |
| `NResize` | 22 | Resize the top edge. |
| `NeResize` | 23 | Resize the top-right corner. |
| `NwResize` | 24 | Resize the top-left corner. |
| `SResize` | 25 | Resize the bottom edge. |
| `SeResize` | 26 | Resize the bottom-right corner. |
| `SwResize` | 27 | Resize the bottom-left corner. |
| `WResize` | 28 | Resize the left edge. |
| `EwResize` | 29 | Resize left and right. |
| `NsResize` | 30 | Resize up and down. |
| `NeswResize` | 31 | Resize along the top-right to bottom-left diagonal. |
| `NwseResize` | 32 | Resize along the top-left to bottom-right diagonal. |
| `ColResize` | 33 | Resize a column. |
| `RowResize` | 34 | Resize a row. |

## RaycastFilterType

`Enum.RaycastFilterType`, item type `EnumRaycastFilterType`. Used by `FilterType` of [RaycastParams](datatypes.md#raycastparams) and [OverlapParams](datatypes.md#overlapparams).

| Item | Value | Description |
|---|---|---|
| `Exclude` | 0 | Skip the listed instances and their descendants. The default. |
| `Include` | 1 | Test only the listed instances and their descendants. |
| `Blacklist` | 0 | Deprecated Roblox name for `Exclude`; returns the `Exclude` item. |
| `Whitelist` | 1 | Deprecated Roblox name for `Include`; returns the `Include` item. |

`Blacklist` and `Whitelist` are not listed by `GetEnumItems`; `Enum.RaycastFilterType.Blacklist == Enum.RaycastFilterType.Exclude` is true. `FilterType` also still accepts the strings `"Exclude"`, `"Include"`, `"Blacklist"` and `"Whitelist"` (deprecated).

## HttpContentType

`Enum.HttpContentType`, item type `EnumHttpContentType`. The `Content-Type` that `HttpService:PostAsync` sends. See [HttpService](services/HttpService.md).

| Item | Value | Content-Type |
|---|---|---|
| `ApplicationJson` | 0 | `application/json` (the default) |
| `ApplicationXml` | 1 | `application/xml` |
| `ApplicationUrlEncoded` | 2 | `application/x-www-form-urlencoded` |
| `TextPlain` | 3 | `text/plain` |
| `TextXml` | 4 | `text/xml` |

## HighlightDepthMode

`Enum.HighlightDepthMode`, item type `EnumHighlightDepthMode`. Used by `Highlight.DepthMode`.

| Item | Value |
|---|---|
| `AlwaysOnTop` | 0 |
| `Occluded` | 1 |

## TextureMapping

`Enum.TextureMapping`, item type `EnumTextureMapping`. Used by `Texture.Mapping` and `Material.Mapping`.

| Item | Value |
|---|---|
| `Tiled` | 0 |
| `Mesh` | 1 |
| `Triplanar` | 2 |

`Tiled` box-projects maps at 4 studs per tile, `Mesh` uses the mesh's own UVs, `Triplanar` blends three projections so curved surfaces have no seams.

## TextureMode

`Enum.TextureMode`, item type `EnumTextureMode`. Used by `Trail.TextureMode`. Same items as Roblox's `Enum.TextureMode`.

| Item | Value |
|---|---|
| `Stretch` | 0 |
| `Wrap` | 1 |
| `Static` | 2 |

`Stretch` repeats the texture `TextureLength` times over the trail's lifetime, `Wrap` repeats it every `TextureLength` studs and moves it with the part, `Static` repeats it every `TextureLength` studs and leaves it where it was laid down.

## MaterialColorMode

`Enum.MaterialColorMode`, item type `EnumMaterialColorMode`. Used by `Material.ColorMode`.

| Item | Value |
|---|---|
| `Multiply` | 0 |
| `Replace` | 1 |

`Multiply` multiplies the part's `Color` by the Material's `Color`; `Replace` ignores the part's colour.

## MaterialPattern

`Enum.MaterialPattern`, item type `EnumMaterialPattern`. Used by `Material.Pattern` and `Texture.Pattern`. Like Roblox's `MaterialVariant.MaterialPattern`.

| Item | Value |
|---|---|
| `Regular` | 0 |
| `Organic` | 1 |

`Regular` repeats the maps as they are. `Organic` breaks up visible tiling: the maps are drawn as soft-edged hexagonal patches, each taken from a random spot of the texture at a random angle and blended so the texture keeps its contrast. It suits non-directional textures such as grass, rock, dirt and sand, and costs three samples per map (nine with `Triplanar` mapping).

## SoundDampeningMode

`Enum.SoundDampeningMode`, item type `EnumSoundDampeningMode`. Used by `SoundService.SoundDampeningMode`. See [SoundService](services/SoundService.md).

| Item | Value |
|---|---|
| `None` | 0 |
| `Room` | 1 |
| `Bathroom` | 2 |
| `Hallway` | 3 |
| `StoneCorridor` | 4 |
| `Cave` | 5 |
| `Tunnel` | 6 |
| `SewerPipe` | 7 |
| `Hangar` | 8 |
| `Arena` | 9 |
| `ConcertHall` | 10 |
| `Cathedral` | 11 |
| `Forest` | 12 |
| `Canyon` | 13 |
| `City` | 14 |
| `Underwater` | 15 |
| `Muffled` | 16 |
| `Radio` | 17 |
| `Telephone` | 18 |
| `Megaphone` | 19 |

## EasingStyle

`Enum.EasingStyle`, item type `EnumEasingStyle`. Used by `TweenInfo.new`, `TweenInfo.EasingStyle` and `TweenService:GetValue`. See [TweenService](services/TweenService.md).

| Item | Value |
|---|---|
| `Linear` | 0 |
| `Sine` | 1 |
| `Quad` | 2 |
| `Cubic` | 3 |
| `Quart` | 4 |
| `Quint` | 5 |
| `Exponential` | 6 |
| `Circular` | 7 |
| `Back` | 8 |
| `Elastic` | 9 |
| `Bounce` | 10 |

## EasingDirection

`Enum.EasingDirection`, item type `EnumEasingDirection`. Used by `TweenInfo.new`, `TweenInfo.EasingDirection` and `TweenService:GetValue`. See [TweenService](services/TweenService.md).

| Item | Value |
|---|---|
| `In` | 0 |
| `Out` | 1 |
| `InOut` | 2 |

## CloudQuality

`Enum.CloudQuality`, item type `EnumCloudQuality`. Used by `VolumetricClouds.Quality`. See [Lighting](lighting.md#volumetricclouds).

| Item | Value |
|---|---|
| `Low` | 0 |
| `Medium` | 1 |
| `High` | 2 |

## AntiAliasingMode

`Enum.AntiAliasingMode`, item type `EnumAntiAliasingMode`. Used by `RunService.AntiAliasing`. See [RunService](services/RunService.md).

| Item | Value |
|---|---|
| `Automatic` | 0 |
| `None` | 1 |
| `FXAA` | 2 |
| `MSAA` | 3 |
| `TAA` | 4 |

## GraphicsQuality

`Enum.GraphicsQuality`, item type `EnumGraphicsQuality`. Used by `RunService.GraphicsQuality`. See [RunService](services/RunService.md#graphics-quality).

| Item | Value |
|---|---|
| `Automatic` | 0 |
| `Low` | 1 |
| `Medium` | 2 |
| `High` | 3 |
| `Ultra` | 4 |

## WindowMode

`Enum.WindowMode`, item type `EnumWindowMode`. Used by `RunService.WindowMode`. See [RunService](services/RunService.md).

| Item | Value |
|---|---|
| `Windowed` | 0 |
| `BorderlessWindow` | 1 |
| `BorderlessFullscreen` | 2 |
| `Fullscreen` | 3 |

## UpscaleFilter

`Enum.UpscaleFilter`, item type `EnumUpscaleFilter`. Used by `RunService.UpscaleFilter`. See [RunService](services/RunService.md).

| Item | Value |
|---|---|
| `Linear` | 0 |
| `Nearest` | 1 |

## ZIndexBehavior

`Enum.ZIndexBehavior`, item type `EnumZIndexBehavior`. Used by `ZIndexBehavior` on `ScreenGui`, `BillboardGui`, `SurfaceGui` and `PluginWidget`.

| Item | Value |
|---|---|
| `Global` | 0 |
| `Sibling` | 1 |

## ApplyStrokeMode

`Enum.ApplyStrokeMode`, item type `EnumApplyStrokeMode`. Used by `UIStroke.ApplyStrokeMode`.

| Item | Value |
|---|---|
| `Contextual` | 0 |
| `Border` | 1 |

## LineJoinMode

`Enum.LineJoinMode`, item type `EnumLineJoinMode`. Used by `UIStroke.LineJoinMode`.

| Item | Value |
|---|---|
| `Round` | 0 |
| `Bevel` | 1 |
| `Miter` | 2 |

## StrokeSizingMode

`Enum.StrokeSizingMode`, item type `EnumStrokeSizingMode`. Used by `UIStroke.StrokeSizingMode`.

| Item | Value |
|---|---|
| `FixedSize` | 0 |
| `ScaledSize` | 1 |

## BorderStrokePosition

`Enum.BorderStrokePosition`, item type `EnumBorderStrokePosition`. Used by `UIStroke.BorderStrokePosition`.

| Item | Value |
|---|---|
| `Outer` | 0 |
| `Center` | 1 |
| `Inner` | 2 |

## BorderMode

`Enum.BorderMode`, item type `EnumBorderMode`. Used by `GuiObject.BorderMode`.

| Item | Value |
|---|---|
| `Outline` | 0 |
| `Middle` | 1 |
| `Inset` | 2 |

## FillDirection

`Enum.FillDirection`, item type `EnumFillDirection`. Used by `UIListLayout.FillDirection` and `UIGridLayout.FillDirection`.

| Item | Value |
|---|---|
| `Horizontal` | 0 |
| `Vertical` | 1 |

## HorizontalAlignment

`Enum.HorizontalAlignment`, item type `EnumHorizontalAlignment`. Used by `UIListLayout.HorizontalAlignment` and `UIGridLayout.HorizontalAlignment`.

| Item | Value |
|---|---|
| `Center` | 0 |
| `Left` | 1 |
| `Right` | 2 |

## VerticalAlignment

`Enum.VerticalAlignment`, item type `EnumVerticalAlignment`. Used by `UIListLayout.VerticalAlignment` and `UIGridLayout.VerticalAlignment`.

| Item | Value |
|---|---|
| `Center` | 0 |
| `Top` | 1 |
| `Bottom` | 2 |

## SortOrder

`Enum.SortOrder`, item type `EnumSortOrder`. Used by `UIListLayout.SortOrder` and `UIGridLayout.SortOrder`.

| Item | Value |
|---|---|
| `Name` | 0 |
| `Custom` | 1 |
| `LayoutOrder` | 2 |

## UIFlexAlignment

`Enum.UIFlexAlignment`, item type `EnumUIFlexAlignment`. Used by `UIListLayout.HorizontalFlex` and `UIListLayout.VerticalFlex`.

| Item | Value |
|---|---|
| `None` | 0 |
| `Fill` | 1 |
| `SpaceAround` | 2 |
| `SpaceBetween` | 3 |
| `SpaceEvenly` | 4 |

## ItemLineAlignment

`Enum.ItemLineAlignment`, item type `EnumItemLineAlignment`. Used by `UIListLayout.ItemLineAlignment`.

| Item | Value |
|---|---|
| `Automatic` | 0 |
| `Start` | 1 |
| `Center` | 2 |
| `End` | 3 |
| `Stretch` | 4 |

## StartCorner

`Enum.StartCorner`, item type `EnumStartCorner`. Used by `UIGridLayout.StartCorner`.

| Item | Value |
|---|---|
| `TopLeft` | 0 |
| `TopRight` | 1 |
| `BottomLeft` | 2 |
| `BottomRight` | 3 |

## TextXAlignment

`Enum.TextXAlignment`, item type `EnumTextXAlignment`. Used by `TextLabel.TextXAlignment`.

| Item | Value |
|---|---|
| `Left` | 0 |
| `Right` | 1 |
| `Center` | 2 |

## TextYAlignment

`Enum.TextYAlignment`, item type `EnumTextYAlignment`. Used by `TextLabel.TextYAlignment`.

| Item | Value |
|---|---|
| `Top` | 0 |
| `Center` | 1 |
| `Bottom` | 2 |

## TextTruncate

`Enum.TextTruncate`, item type `EnumTextTruncate`. Used by `TextLabel.TextTruncate`.

| Item | Value |
|---|---|
| `None` | 0 |
| `AtEnd` | 1 |
| `SplitWord` | 2 |

## FontWeight

`Enum.FontWeight`, item type `EnumFontWeight`. Used by `TextLabel.FontWeight`. Values run from 100 (`Thin`) to 900 (`Heavy`).

| Item | Value |
|---|---|
| `Thin` | 100 |
| `ExtraLight` | 200 |
| `Light` | 300 |
| `Regular` | 400 |
| `Medium` | 500 |
| `SemiBold` | 600 |
| `Bold` | 700 |
| `ExtraBold` | 800 |
| `Heavy` | 900 |

## FontStyle

`Enum.FontStyle`, item type `EnumFontStyle`. Used by `TextLabel.FontStyle`.

| Item | Value |
|---|---|
| `Normal` | 0 |
| `Italic` | 1 |

## ScaleType

`Enum.ScaleType`, item type `EnumScaleType`. Used by `ImageLabel.ScaleType`.

| Item | Value |
|---|---|
| `Stretch` | 0 |
| `Slice` | 1 |
| `Tile` | 2 |
| `Fit` | 3 |
| `Crop` | 4 |

## ResamplerMode

`Enum.ResamplerMode`, item type `EnumResamplerMode`. Used by `ImageLabel.ResampleMode`.

| Item | Value |
|---|---|
| `Default` | 0 |
| `Pixelated` | 1 |

## ScrollingDirection

`Enum.ScrollingDirection`, item type `EnumScrollingDirection`. Used by `ScrollingFrame.ScrollingDirection`.

| Item | Value |
|---|---|
| `X` | 1 |
| `Y` | 2 |
| `XY` | 4 |

## ScrollBarInset

`Enum.ScrollBarInset`, item type `EnumScrollBarInset`. Used by `ScrollingFrame.HorizontalScrollBarInset` and `ScrollingFrame.VerticalScrollBarInset`.

| Item | Value |
|---|---|
| `None` | 0 |
| `ScrollBar` | 1 |
| `Always` | 2 |

## VerticalScrollBarPosition

`Enum.VerticalScrollBarPosition`, item type `EnumVerticalScrollBarPosition`. Used by `ScrollingFrame.VerticalScrollBarPosition`.

| Item | Value |
|---|---|
| `Right` | 0 |
| `Left` | 1 |

## AutomaticSize

`Enum.AutomaticSize`, item type `EnumAutomaticSize`. Used by `GuiObject.AutomaticSize` and `ScrollingFrame.AutomaticCanvasSize`.

| Item | Value |
|---|---|
| `None` | 0 |
| `X` | 1 |
| `Y` | 2 |
| `XY` | 3 |

## SizeConstraint

`Enum.SizeConstraint`, item type `EnumSizeConstraint`. Used by `GuiObject.SizeConstraint`.

| Item | Value |
|---|---|
| `RelativeXY` | 0 |
| `RelativeXX` | 1 |
| `RelativeYY` | 2 |

## AspectType

`Enum.AspectType`, item type `EnumAspectType`. Used by `UIAspectRatioConstraint.AspectType`.

| Item | Value |
|---|---|
| `FitWithinMaxSize` | 0 |
| `ScaleWithParentSize` | 1 |

## DominantAxis

`Enum.DominantAxis`, item type `EnumDominantAxis`. Used by `UIAspectRatioConstraint.DominantAxis`.

| Item | Value |
|---|---|
| `Width` | 0 |
| `Height` | 1 |

## SurfaceGuiSizingMode

`Enum.SurfaceGuiSizingMode`, item type `EnumSurfaceGuiSizingMode`. Used by `SurfaceGui.SizingMode`.

| Item | Value |
|---|---|
| `FixedSize` | 0 |
| `PixelsPerStud` | 1 |

## QualityFalloff

`Enum.QualityFalloff`, item type `EnumQualityFalloff`. Used by `NaniteGroup.Falloff`: how quality falls between `FullQualityDistance` and `LowestQualityDistance`.

| Item | Value |
|---|---|
| `Linear` | 0 |
| `Smooth` | 1 |
| `Exponential` | 2 |
| `Custom` | 3 |

## Allocation

`Enum.Allocation`, item type `EnumAllocation`. The element kinds of [Alloc buffers](alloc.md): `Alloc(Enum.Allocation.Vector3, 100)` and the leaves of a schema. Unlike other enums, each item also has its own type, `EnumAllocation_` plus the item name (for example `EnumAllocation_Vector3`), so `Alloc` can return a typed buffer for each kind.

| Item | Value |
|---|---|
| `Number` | 0 |
| `F64` | 1 |
| `F32` | 2 |
| `I8` | 3 |
| `I16` | 4 |
| `I32` | 5 |
| `U8` | 6 |
| `U16` | 7 |
| `U32` | 8 |
| `Boolean` | 9 |
| `Vector2` | 10 |
| `Vector3` | 11 |
| `Color3` | 12 |
| `CFrame` | 13 |
| `UDim` | 14 |
| `UDim2` | 15 |
| `Rect` | 16 |
| `Ray` | 17 |

## ReflectionProbeMode

`Enum.ReflectionProbeMode`, item type `EnumReflectionProbeMode`. Used by `ReflectionProbe.Mode`. See [ReflectionProbe](classes/ReflectionProbe.md).

| Item | Value |
|---|---|
| `Baked` | 0 |
| `Realtime` | 1 |

## LensFlareStyle

`Enum.LensFlareStyle`, item type `EnumLensFlareStyle`. Used by `LensFlare.Style`: `Glow` is the glow and a star, `Ghosts` adds ghosts along the line through the screen center, `Anamorphic` swaps the star for a horizontal streak.

| Item | Value |
|---|---|
| `Glow` | 0 |
| `Ghosts` | 1 |
| `Anamorphic` | 2 |

## LightTextureLayout

`Enum.LightTextureLayout`, item type `EnumLightTextureLayout`. Used by `LightTexture.Layout`: how a point light's image is packed as a cube map.

| Item | Value |
|---|---|
| `CrossVertical` | 0 |
| `CrossHorizontal` | 1 |
| `SequenceVertical` | 2 |
| `SequenceHorizontal` | 3 |

## DepthOfFieldMode

`Enum.DepthOfFieldMode`, item type `EnumDepthOfFieldMode`. Used by `PostProcessing.DepthOfFieldMode`.

| Item | Value |
|---|---|
| `Gaussian` | 0 |
| `Bokeh` | 1 |

## Tonemapper

`Enum.Tonemapper`, item type `EnumTonemapper`. Used by `PostProcessing.Tonemapper`. `Automatic` is `TonyMcMapface` with Realistic lighting and `ReinhardLuminance` with Soft lighting.

| Item | Value |
|---|---|
| `Automatic` | 0 |
| `None` | 1 |
| `Reinhard` | 2 |
| `ReinhardLuminance` | 3 |
| `AcesFitted` | 4 |
| `AgX` | 5 |
| `SomewhatBoringDisplayTransform` | 6 |
| `TonyMcMapface` | 7 |
| `BlenderFilmic` | 8 |
| `KhronosPbrNeutral` | 9 |

## ReflectionQuality

`Enum.ReflectionQuality`, item type `EnumReflectionQuality`. Used by `PostProcessing.ReflectionQuality`: how many steps screen-space reflections trace (6, 12 or 32).

| Item | Value |
|---|---|
| `Low` | 0 |
| `Medium` | 1 |
| `High` | 2 |
