# Datatypes

Datatypes are the value types that instance properties and engine functions use. They are immutable: every property is read-only, so build a new value when you need a different one.

Most datatypes have a global table of constructors, listed under [Globals](globals.md#datatype-constructors). The last three sections cover the plain tables used by raycasts and overlap queries. Enum items are described on [Enums](enums.md).

## Vector3

A three-component vector. Positions, sizes, directions and velocities use it.

**Constructors**

| Constructor | Description |
|---|---|
| `Vector3.new(x: number?, y: number?, z: number?)` | Creates a vector. Missing components are 0. |
| `Vector3.zero` | `0, 0, 0` |
| `Vector3.one` | `1, 1, 1` |
| `Vector3.xAxis` | `1, 0, 0` |
| `Vector3.yAxis` | `0, 1, 0` |
| `Vector3.zAxis` | `0, 0, 1` |

**Properties**

| Property | Type | Description |
|---|---|---|
| `X`, `Y`, `Z` | number | The components. |
| `Magnitude` | number | The length of the vector. |
| `Unit` | Vector3 | The vector scaled to length 1. A zero vector gives NaN components. |

**Methods**

| Method | Returns | Description |
|---|---|---|
| `Abs()` | Vector3 | Absolute value of each component. |
| `Ceil()` | Vector3 | Each component rounded up. |
| `Floor()` | Vector3 | Each component rounded down. |
| `Sign()` | Vector3 | Each component as -1, 0 or 1. |
| `Cross(other: Vector3)` | Vector3 | The cross product. |
| `Dot(other: Vector3)` | number | The dot product. |
| `Angle(other: Vector3, axis: Vector3?)` | number | The angle between the two vectors in radians, from 0 to pi. With `axis`, the angle is negative when `self:Cross(other)` points away from `axis`. |
| `Lerp(goal: Vector3, alpha: number)` | Vector3 | `self + (goal - self) * alpha`. `alpha` is not clamped. |
| `Max(...: Vector3)` | Vector3 | The largest value of each component across `self` and the arguments. |
| `Min(...: Vector3)` | Vector3 | The smallest value of each component across `self` and the arguments. |
| `FuzzyEq(other: Vector3, epsilon: number?)` | boolean | True when every component differs by at most `epsilon` (default `1e-5`). |

**Operators**

| Expression | Result |
|---|---|
| `a + b`, `a - b`, `a * b`, `a / b` | Vector3, computed per component. |
| `a // b` | Vector3, `a / b` rounded down per component. |
| `v * n`, `n * v`, `v / n`, `v // n` | Vector3. The number applies to every component. |
| `v + n`, `v - n` | Vector3. The number is added to or subtracted from every component. |
| `-v` | Vector3 with every component negated. |
| `a == b` | True when all components are exactly equal. Use `FuzzyEq` to allow for rounding. |
| `tostring(v)` | `"1, 2, 3"` |

The type definitions only declare vector-with-vector `+` and `-`, so luau-lsp reports `v + 1` as a type error even though it runs.

```lua
local start = Vector3.new(0, 5, 0)
local finish = Vector3.new(10, 5, 0)
local direction = (finish - start).Unit
local halfway = start:Lerp(finish, 0.5)
print(direction, halfway, (finish - start).Magnitude)
```

## Vector2

A two-component vector. Screen positions, viewport and window sizes, and image offsets use it.

**Constructors**

| Constructor | Description |
|---|---|
| `Vector2.new(x: number?, y: number?)` | Creates a vector. Missing components are 0. |
| `Vector2.zero` | `0, 0` |
| `Vector2.one` | `1, 1` |
| `Vector2.xAxis` | `1, 0` |
| `Vector2.yAxis` | `0, 1` |

**Properties**

| Property | Type | Description |
|---|---|---|
| `X`, `Y` | number | The components. |
| `Magnitude` | number | The length of the vector. |
| `Unit` | Vector2 | The vector scaled to length 1. A zero vector stays zero. |

**Methods**

| Method | Returns | Description |
|---|---|---|
| `Abs()` | Vector2 | Absolute value of each component. |
| `Floor()` | Vector2 | Each component rounded down. |
| `Ceil()` | Vector2 | Each component rounded up. |
| `Dot(other: Vector2)` | number | The dot product. |
| `Cross(other: Vector2)` | number | `self.X * other.Y - self.Y * other.X`. |
| `Lerp(goal: Vector2, alpha: number)` | Vector2 | `self + (goal - self) * alpha`. `alpha` is not clamped. |
| `Max(...: Vector2)` | Vector2 | The largest value of each component across `self` and the arguments. |
| `Min(...: Vector2)` | Vector2 | The smallest value of each component across `self` and the arguments. |
| `FuzzyEq(other: Vector2, epsilon: number?)` | boolean | True when both components differ by at most `epsilon` (default `1e-5`). |

**Operators**

| Expression | Result |
|---|---|
| `a + b`, `a - b`, `a * b`, `a / b` | Vector2, computed per component. |
| `v + n`, `v - n`, `v * n`, `n * v`, `v / n` | Vector2. The number applies to every component. |
| `-v` | Vector2 with both components negated. |
| `a == b` | True when both components are exactly equal. |
| `tostring(v)` | `"1, 2"` |

```lua
local ui = game:GetService("GameUI")
local center = ui:GetViewportSize() / 2
print("center of the screen:", center)
```

## CFrame

A coordinate frame: a position plus a rotation. Part placement, cameras and bones use it. Angles are in radians. `LookVector` points along the frame's negative Z axis.

When you assign a CFrame to a property (a part's `CFrame`, `Pivot` or `WorldPivot`, a Camera, a Bone and so on) or pass it to `PivotTo`, its rotation is cleaned up first: the axes are made unit length and at right angles again, keeping `XVector`'s direction. So rounding error from multiplying CFrames every frame can never build up in a part. A CFrame with NaN or infinite components, or one whose rotation has collapsed (an axis of length 0, or `XVector` and `YVector` pointing the same way), is refused with an error instead of being stored.

**Constructors**

| Constructor | Description |
|---|---|
| `CFrame.new()` | No offset and no rotation. |
| `CFrame.new(position: Vector3)` | At `position`, no rotation. |
| `CFrame.new(position: Vector3, lookAt: Vector3)` | At `position`, facing `lookAt`, with world up as the up direction. |
| `CFrame.new(x, y, z)` | At `x, y, z`, no rotation. |
| `CFrame.new(x, y, z, qX, qY, qZ, qW)` | Position plus a quaternion. The quaternion is normalized. |
| `CFrame.new(x, y, z, R00, R01, R02, R10, R11, R12, R20, R21, R22)` | Position plus a rotation matrix, given row by row. |
| `CFrame.identity` | Same as `CFrame.new()`. |
| `CFrame.lookAt(at: Vector3, lookAt: Vector3, up: Vector3?)` | At `at`, facing `lookAt`. `up` defaults to `Vector3.yAxis`. If both points are the same, there is no rotation. |
| `CFrame.Angles(rx: number?, ry: number?, rz: number?)` | A rotation with the matrix `Rx * Ry * Rz`. Missing angles are 0. |
| `CFrame.fromEulerAnglesXYZ(rx: number?, ry: number?, rz: number?)` | Same as `CFrame.Angles`. |
| `CFrame.fromEulerAnglesYXZ(rx: number?, ry: number?, rz: number?)` | A rotation with the matrix `Ry * Rx * Rz`. |
| `CFrame.fromOrientation(rx: number?, ry: number?, rz: number?)` | Same as `CFrame.fromEulerAnglesYXZ`. |
| `CFrame.fromAxisAngle(axis: Vector3, angle: number)` | A rotation of `angle` around `axis`. A zero axis gives no rotation. |
| `CFrame.fromMatrix(position: Vector3, vX: Vector3, vY: Vector3, vZ: Vector3?)` | Uses `vX`, `vY` and `vZ` as the right, up and back vectors. `vZ` defaults to `vX:Cross(vY).Unit`. |

`CFrame.new` with any other number of arguments errors with `invalid number of arguments to CFrame.new: N`. The rotation constructors return frames at the origin.

**Properties**

| Property | Type | Description |
|---|---|---|
| `Position` | Vector3 | The position. |
| `Rotation` | CFrame | The same rotation at the origin. |
| `X`, `Y`, `Z` | number | The position components. |
| `LookVector` | Vector3 | The forward direction (negative Z axis). |
| `RightVector` | Vector3 | The right direction (X axis). |
| `UpVector` | Vector3 | The up direction (Y axis). |
| `XVector` | Vector3 | Same as `RightVector`. |
| `YVector` | Vector3 | Same as `UpVector`. |
| `ZVector` | Vector3 | The Z axis, the opposite of `LookVector`. |

**Methods**

| Method | Returns | Description |
|---|---|---|
| `Inverse()` | CFrame | The inverse frame, so `cf * cf:Inverse()` is the identity. |
| `Lerp(goal: CFrame, alpha: number)` | CFrame | Moves the position linearly and turns the rotation along the shortest arc. |
| `Orthonormalize()` | CFrame | Rebuilds the rotation so its axes are unit length and at right angles, keeping the X axis direction. |
| `ToWorldSpace(...: CFrame)` | ...CFrame | `self * cf` for each argument. |
| `ToObjectSpace(...: CFrame)` | ...CFrame | `self:Inverse() * cf` for each argument. |
| `PointToWorldSpace(...: Vector3)` | ...Vector3 | `self * point` for each argument. |
| `PointToObjectSpace(...: Vector3)` | ...Vector3 | `self:Inverse() * point` for each argument. |
| `VectorToWorldSpace(...: Vector3)` | ...Vector3 | Rotates each vector by the frame, ignoring the position. |
| `VectorToObjectSpace(...: Vector3)` | ...Vector3 | Rotates each vector by the inverse rotation, ignoring the position. |
| `GetComponents()` | 12 numbers | `x, y, z, R00, R01, R02, R10, R11, R12, R20, R21, R22`. |
| `components()` | 12 numbers | Same as `GetComponents`. |
| `ToEulerAnglesXYZ()` | number, number, number | Angles that give this rotation through `CFrame.Angles`. |
| `ToEulerAnglesYXZ()` | number, number, number | Angles that give this rotation through `CFrame.fromEulerAnglesYXZ`. |
| `ToOrientation()` | number, number, number | Same as `ToEulerAnglesYXZ`. |
| `ToAxisAngle()` | Vector3, number | The rotation axis and the angle around it. |
| `FuzzyEq(other: CFrame, epsilon: number?)` | boolean | True when all 12 components differ by at most `epsilon` (default `1e-5`). |

**Operators**

| Expression | Result |
|---|---|
| `a * b` | CFrame: `b` applied in the space of `a`. |
| `cf * v` | Vector3: the point `v` moved from object space to world space. |
| `cf + v`, `cf - v` | CFrame moved by `v` in world space. The rotation stays the same. |
| `a == b` | True when position and rotation are exactly equal. |
| `tostring(cf)` | The 12 components separated by commas. |

```lua
local door = workspace.Door
local hinge = door.CFrame * CFrame.new(-2, 0, 0)
door.CFrame = hinge * CFrame.Angles(0, math.rad(90), 0) * CFrame.new(2, 0, 0)

local camera = workspace.CurrentCamera
camera.CFrame = CFrame.lookAt(Vector3.new(0, 10, 20), door.Position)

local ahead = door.CFrame * Vector3.new(0, 0, -5)
local offset = door.CFrame:ToObjectSpace(workspace.Handle.CFrame)
```

## Color3

An RGB color. Each component is usually between 0 and 1. Components are not clamped.

**Constructors**

| Constructor | Description |
|---|---|
| `Color3.new(r: number?, g: number?, b: number?)` | Components from 0 to 1. Missing components are 0. |
| `Color3.fromRGB(r: number?, g: number?, b: number?)` | Components from 0 to 255. Missing components are 0. |
| `Color3.fromHSV(h: number, s: number, v: number)` | Hue, saturation and value from 0 to 1. The hue wraps around. |
| `Color3.fromHex(hex: string)` | A 6-digit or 3-digit hex string, with or without `#`. Errors with `... is not a valid hex color` otherwise. |

**Properties**

| Property | Type | Description |
|---|---|---|
| `R`, `G`, `B` | number | The red, green and blue components. |

**Methods**

| Method | Returns | Description |
|---|---|---|
| `Lerp(goal: Color3, alpha: number)` | Color3 | Blends each component toward `goal`. |
| `ToHex()` | string | Six lowercase hex digits without `#`, for example `"ff8000"`. Components are clamped to 0 to 1 first. |
| `ToHSV()` | number, number, number | Hue, saturation and value from 0 to 1. |

**Operators**

| Expression | Result |
|---|---|
| `a == b` | True when all components are exactly equal. |
| `tostring(c)` | `"1, 0.5, 0"` |

Color3 properties also accept a hex string.

```lua
part.Color = Color3.fromRGB(255, 128, 0)
part.Color = "#3080ff"
local h, s, v = part.Color:ToHSV()
print(part.Color:ToHex(), h, s, v)
```

## UDim

One GUI dimension: a fraction of the parent's size plus a pixel offset. `UICorner.CornerRadius`, the `UIPadding` sides and `UIStroke.BorderOffset` use it.

**Constructors**

| Constructor | Description |
|---|---|
| `UDim.new(scale: number?, offset: number?)` | Missing values are 0. |

**Properties**

| Property | Type | Description |
|---|---|---|
| `Scale` | number | Fraction of the parent's size. |
| `Offset` | number | Pixels added on top. |

**Methods**

| Method | Returns | Description |
|---|---|---|
| `Lerp(goal: UDim, alpha: number)` | UDim | Blends scale and offset toward `goal`. |

**Operators**

| Expression | Result |
|---|---|
| `a + b`, `a - b` | UDim with scale and offset added or subtracted. |
| `-u` | UDim with both values negated. |
| `a == b` | True when both values are exactly equal. |
| `tostring(u)` | `"0.5, 10"` |

```lua
local corner = Instance.new("UICorner", frame)
corner.CornerRadius = UDim.new(0, 8)
```

## UDim2

A GUI position or size: one [UDim](#udim) for X and one for Y. `GuiObject.Position`, `GuiObject.Size` and `ScrollingFrame.CanvasSize` use it.

**Constructors**

| Constructor | Description |
|---|---|
| `UDim2.new(xScale: number?, xOffset: number?, yScale: number?, yOffset: number?)` | Missing values are 0. |
| `UDim2.new(x: UDim, y: UDim)` | From two UDims. |
| `UDim2.fromScale(x: number?, y: number?)` | Scale only, offsets 0. |
| `UDim2.fromOffset(x: number?, y: number?)` | Offset only, scales 0. |

**Properties**

| Property | Type | Description |
|---|---|---|
| `X` | UDim | The horizontal dimension. |
| `Y` | UDim | The vertical dimension. |
| `Width` | UDim | Same as `X`. |
| `Height` | UDim | Same as `Y`. |

**Methods**

| Method | Returns | Description |
|---|---|---|
| `Lerp(goal: UDim2, alpha: number)` | UDim2 | Blends all four values toward `goal`. |

**Operators**

| Expression | Result |
|---|---|
| `a + b`, `a - b` | UDim2 with each value added or subtracted. |
| `-u` | UDim2 with every value negated. |
| `a == b` | True when all four values are exactly equal. |
| `tostring(u)` | `"{0.5, 0}, {0, 40}"` |

```lua
frame.Size = UDim2.new(0.5, 0, 0, 40)
frame.Position = UDim2.fromScale(0.25, 0.1)
frame.Position += UDim2.fromOffset(0, 8)
```

## Rect

An axis-aligned rectangle given by two corners. `ImageLabel.SliceCenter` uses it.

**Constructors**

| Constructor | Description |
|---|---|
| `Rect.new(minX: number?, minY: number?, maxX: number?, maxY: number?)` | Missing values are 0. |
| `Rect.new(min: Vector2, max: Vector2)` | From two corners. |

**Properties**

| Property | Type | Description |
|---|---|---|
| `Min` | Vector2 | The minimum corner, as passed to the constructor. |
| `Max` | Vector2 | The maximum corner, as passed to the constructor. |
| `Width` | number | `Max.X - Min.X` |
| `Height` | number | `Max.Y - Min.Y` |

**Operators**

| Expression | Result |
|---|---|
| `a == b` | True when both corners are exactly equal. |
| `tostring(r)` | `"10, 10, 54, 54"` |

```lua
image.SliceCenter = Rect.new(10, 10, 54, 54)
print(image.SliceCenter.Width)
```

## Ray

A half-line with an origin and a direction. `Camera:ViewportPointToRay`, `Camera:ScreenPointToRay` and `Mouse.UnitRay` return rays.

**Constructors**

| Constructor | Description |
|---|---|
| `Ray.new(origin: Vector3?, direction: Vector3?)` | Missing values are `Vector3.zero`. |

**Properties**

| Property | Type | Description |
|---|---|---|
| `Origin` | Vector3 | The start point. |
| `Direction` | Vector3 | The direction, with its length. |
| `Unit` | Ray | The same ray with a direction of length 1. |

**Methods**

| Method | Returns | Description |
|---|---|---|
| `ClosestPoint(point: Vector3)` | Vector3 | The point on the ray closest to `point`. Points behind the origin give the origin. |
| `Distance(point: Vector3)` | number | The distance from `point` to `ClosestPoint(point)`. |

**Operators**

| Expression | Result |
|---|---|
| `a == b` | True when origin and direction are exactly equal. |
| `tostring(r)` | `"{0, 5, 0}, {0, -1, 0}"` |

To find what a ray hits, pass its origin and a direction scaled to the distance you want to `workspace:Raycast`.

```lua
local camera = workspace.CurrentCamera
local ray = camera:ViewportPointToRay(400, 300)
local result = workspace:Raycast(ray.Origin, ray.Unit.Direction * 500)
```

## ColorSequenceKeypoint

One point of a [ColorSequence](#colorsequence).

| Member | Type | Description |
|---|---|---|
| `ColorSequenceKeypoint.new(time: number, color: Color3)` | constructor | Creates a keypoint. |
| `Time` | number | Where the keypoint sits, from 0 to 1. |
| `Value` | Color3 | The color at that point. |

Keypoints compare with `==` and print as `"time r, g, b"`.

## ColorSequence

A color gradient over time 0 to 1. `UIGradient.Color` uses it.

**Constructors**

| Constructor | Description |
|---|---|
| `ColorSequence.new(color: Color3)` | The same color everywhere. |
| `ColorSequence.new(start: Color3, finish: Color3)` | A blend from `start` at 0 to `finish` at 1. |
| `ColorSequence.new(keypoints: { ColorSequenceKeypoint })` | From a list of keypoints. |

A keypoint list needs 2 to 20 keypoints, sorted by time, with the first at time 0 and the last at time 1. Otherwise the constructor errors and says which rule failed.

**Properties**

| Property | Type | Description |
|---|---|---|
| `Keypoints` | { ColorSequenceKeypoint } | A copy of the keypoints, in order. |

**Methods**

| Method | Returns | Description |
|---|---|---|
| `Evaluate(time: number)` | Color3 | The color at `time`, blended linearly between keypoints. `time` is clamped to 0 to 1. |

Sequences compare with `==`. ColorSequence properties also accept a single Color3.

```lua
local gradient = Instance.new("UIGradient", frame)
gradient.Color = ColorSequence.new({
	ColorSequenceKeypoint.new(0, Color3.fromRGB(255, 80, 80)),
	ColorSequenceKeypoint.new(0.5, Color3.fromRGB(255, 220, 80)),
	ColorSequenceKeypoint.new(1, Color3.fromRGB(80, 160, 255)),
})
print(gradient.Color:Evaluate(0.25))
```

## NumberSequenceKeypoint

One point of a [NumberSequence](#numbersequence).

| Member | Type | Description |
|---|---|---|
| `NumberSequenceKeypoint.new(time: number, value: number, envelope: number?)` | constructor | Creates a keypoint. `envelope` defaults to 0, and negative values become 0. |
| `Time` | number | Where the keypoint sits, from 0 to 1. |
| `Value` | number | The value at that point. |
| `Envelope` | number | The envelope stored with the keypoint. `Evaluate` does not use it. |

Keypoints compare with `==` and print as `"time value envelope"`.

## NumberSequence

A number curve over time 0 to 1. `UIGradient.Transparency` uses it.

**Constructors**

| Constructor | Description |
|---|---|
| `NumberSequence.new(value: number)` | The same value everywhere. |
| `NumberSequence.new(start: number, finish: number)` | A line from `start` at 0 to `finish` at 1. |
| `NumberSequence.new(keypoints: { NumberSequenceKeypoint })` | From a list of keypoints. |

The keypoint rules are the same as for [ColorSequence](#colorsequence): 2 to 20 keypoints, sorted, first at 0, last at 1.

**Properties**

| Property | Type | Description |
|---|---|---|
| `Keypoints` | { NumberSequenceKeypoint } | A copy of the keypoints, in order. |

**Methods**

| Method | Returns | Description |
|---|---|---|
| `Evaluate(time: number)` | number | The value at `time`, interpolated linearly between keypoints. `time` is clamped to 0 to 1. |

Sequences compare with `==`. NumberSequence properties also accept a single number.

```lua
gradient.Transparency = NumberSequence.new(0, 1)
print(gradient.Transparency:Evaluate(0.5))
```

## TweenInfo

How a tween plays. Create it with `TweenInfo.new` and pass it to `TweenService:Create`. See [TweenService](services/TweenService.md).

**Constructors**

`TweenInfo.new(time: number?, easingStyle: EnumEasingStyle?, easingDirection: EnumEasingDirection?, repeatCount: number?, reverses: boolean?, delayTime: number?)`

| Argument | Default | Description |
|---|---|---|
| `time` | 1 | Seconds for one play. A negative or non-finite value errors with `TweenInfo time must be a non-negative number`. |
| `easingStyle` | `Enum.EasingStyle.Quad` | The easing curve. Must be an [EasingStyle](enums.md#easingstyle) item, not a string. |
| `easingDirection` | `Enum.EasingDirection.Out` | Which end the curve applies to. Must be an [EasingDirection](enums.md#easingdirection) item. |
| `repeatCount` | 0 | Extra plays after the first. A negative value repeats forever. |
| `reverses` | false | When true, each play runs forward and then back. |
| `delayTime` | 0 | Seconds to wait before starting. Negative or non-finite values become 0. |

**Properties**

| Property | Type |
|---|---|
| `Time` | number |
| `EasingStyle` | EnumEasingStyle |
| `EasingDirection` | EnumEasingDirection |
| `RepeatCount` | number |
| `Reverses` | boolean |
| `DelayTime` | number |

`tostring(info)` gives `"TweenInfo(1, Quad, Out, 0, false, 0)"`. `TweenService:Create` also takes a plain number of seconds instead of a TweenInfo, which makes a linear tween.

```lua
local info = TweenInfo.new(2, Enum.EasingStyle.Bounce, Enum.EasingDirection.Out, -1, true)
game:GetService("TweenService"):Create(part, info, { Position = Vector3.new(0, 10, 0) }):Play()
```

## AssetRef

A reference to a file in the project's `assets` folder. Asset properties such as `MeshPart.MeshId`, `ImageLabel.Image`, `TextLabel.FontFace` and `Sound.SoundId` hold one. There is no constructor: get one from `AssetService:GetAsset(path)`. See [AssetService](services/AssetService.md).

**Properties**

| Property | Type | Description |
|---|---|---|
| `Path` | string | The path inside the assets folder. A single mesh inside a model file is written `file#MeshName`. |
| `Name` | string | The file name without its extension, or the mesh name after `#`. |
| `Kind` | string | `"Mesh"`, `"Image"`, `"Shader"` or `"Video"`, from the file type. Any other file is `"Any"`. |

**Operators**

| Expression | Result |
|---|---|
| `a == b` | True when both refer to the same path. |
| `tostring(ref)` | The path. |

Asset properties only accept an AssetRef, an `Asset` loaded through `AssetService`, or `nil`. Assigning a string errors and tells you to use `AssetService:GetAsset`. Assigning a file of the wrong type errors with `<Property> needs a <Kind> asset, but <path> is not one`. Reading an empty asset property gives `nil`.

`GetAsset` errors with `... is not a valid asset path` for paths that leave the assets folder, and with `Asset ... was not found` when the file does not exist.

```lua
local assets = game:GetService("AssetService")
local image = assets:GetAsset("ui/logo.png")
print(image.Name, image.Kind, image.Path)
workspace.Billboard.SurfaceGui.Logo.Image = image
```

## RaycastParams

Options for `workspace:Raycast(origin, direction, params?)` and `workspace:BulkRaycastAsync(rays, params?)`. `RaycastParams.new()` returns a table with these fields:

| Field | Type | Default | Description |
|---|---|---|---|
| `FilterDescendantsInstances` | { Instance } | `{}` | The instances the filter applies to. A listed instance covers itself and all its descendants. |
| `FilterType` | [Enum.RaycastFilterType](enums.md#raycastfiltertype) | `Exclude` | `Exclude` skips the listed parts. `Include` tests only the listed parts. |
| `RespectCanCollide` | boolean | false | When true, parts with `CanCollide` off are skipped. |
| `IncludeTransparent` | boolean | false | When false, parts with `Transparency` of 1 or more are skipped. |

Reading `FilterType` from a `RaycastParams.new()` table always returns an `Enum.RaycastFilterType` item. Assigning checks the value at once: anything other than an `Enum.RaycastFilterType` item or one of the strings below errors with `Unknown FilterType ...`.

> **Deprecated: strings.** `FilterType` still accepts the strings `"Exclude"` and `"Include"`, and the older names `"Blacklist"` (Exclude) and `"Whitelist"` (Include), which are also items of the enum (`Enum.RaycastFilterType.Blacklist == Enum.RaycastFilterType.Exclude`). They keep working, but new code should use `Enum.RaycastFilterType.Exclude` and `Enum.RaycastFilterType.Include`. A string assigned to a `RaycastParams.new()` table reads back as the enum item.

Any table with these fields works in place of `RaycastParams.new()`, with an enum item or a string as `FilterType`; missing fields use the defaults.

The ray's length is the length of `direction`, so scale it to the distance you want. A zero direction hits nothing. A `Union` is never returned itself; the parts inside it are tested instead.

```lua
local params = RaycastParams.new()
params.FilterType = Enum.RaycastFilterType.Exclude
params.FilterDescendantsInstances = { workspace.Player }
local result = workspace:Raycast(Vector3.new(0, 50, 0), Vector3.new(0, -100, 0), params)
if result then
	print(result.Instance.Name, result.Position)
end
```

See [Workspace](services/Workspace.md).

## RaycastResult

The table `workspace:Raycast` returns when the ray hits a part. It returns `nil` on a miss.

| Field | Type | Description |
|---|---|---|
| `Instance` | BasePart | The part that was hit. |
| `Position` | Vector3 | The hit point in world space. |
| `Normal` | Vector3 | The unit surface normal at the hit point. |
| `Distance` | number | The distance from the origin to `Position`. |

```lua
local origin = Vector3.new(0, 10, 0)
local result = workspace:Raycast(origin, Vector3.new(0, -20, 0))
if result then
	print("ground", result.Instance.Name, "at", result.Distance, "studs, normal", result.Normal)
end
```

## OverlapParams

Options for the [Workspace](services/Workspace.md) overlap queries `GetPartBoundsInBox`, `GetPartBoundsInRadius` and `GetPartsInPart`. `OverlapParams.new()` returns a table with these fields:

| Field | Type | Default | Description |
|---|---|---|---|
| `FilterDescendantsInstances` | { Instance } | `{}` | The instances the filter applies to, with all their descendants. |
| `FilterType` | [Enum.RaycastFilterType](enums.md#raycastfiltertype) | `Exclude` | `Exclude` skips the listed parts. `Include` returns only the listed parts. Strings still work, as for [RaycastParams](#raycastparams) (deprecated). |
| `RespectCanCollide` | boolean | false | When true, parts with `CanCollide` off are skipped. |
| `MaxParts` | number | 0 | Stops after this many parts. 0 means no limit. |
| `CollisionGroup` | string | `"Default"` | Only parts whose collision group can collide with this group are returned. An empty string turns the check off. |

Parts with `CanQuery` off are never returned. Ball parts are tested as spheres and every other part as a box of its `Size`. A `Union` is never returned itself; the parts inside it are tested instead. `GetPartsInPart` never returns the part you pass in.

Any table with these fields works in place of `OverlapParams.new()`. Missing fields use the defaults, except that a missing `CollisionGroup` turns the group check off.

```lua
local params = OverlapParams.new()
params.FilterType = Enum.RaycastFilterType.Include
params.FilterDescendantsInstances = { workspace.Pickups }
for _, part in workspace:GetPartBoundsInRadius(Vector3.new(0, 3, 0), 6, params) do
	print("near", part.Name)
end
```

## Random

A seeded random number generator. Each `Random` has its own state, so two generators made with the same seed return the same sequence. It uses the PCG32 algorithm.

```lua
local rng = Random.new(1234)
print(rng:NextInteger(1, 6), rng:NextNumber())
```

### Constructor

`Random.new(seed: number?)` makes a generator. Without a seed it is seeded from the operating system's entropy, so every run differs. Whole-number seeds are used exactly; other numbers use their bit pattern.

### Properties

| Name | Type | Description |
|---|---|---|
| `Seed` | number | The seed it was made with (read-only). |

### Methods

| Method | Returns | Description |
|---|---|---|
| `NextInteger(min, max)` | number | A whole number from `min` to `max`, both included, with no bias. Fractional bounds are rounded down. `min` greater than `max` raises an error. |
| `NextNumber(min?, max?)` | number | A number from `min` (default 0) up to but not including `max` (default 1). |
| `NextUnitVector()` | Vector3 | A direction picked evenly over the sphere, length 1. |
| `Shuffle(array)` | () | Shuffles an array in place. Tables with gaps or non-array keys raise an error. |
| `Clone()` | Random | A copy with the same seed and current position; both then return the same values. |
| `NextBool(chance?)` | boolean | `true` with probability `chance` (default 0.5). |
| `NextChoice(array)` | any | A random item of the array, or `nil` for an empty one. |
| `NextWeighted(choices)` | any | A key of `choices` picked by its weight: `{ Common = 70, Rare = 25, Legendary = 5 }`. Weights of 0 are never picked. String, number and boolean keys are picked in a fixed order, so seeded results repeat. |
| `NextGaussian(mean?, deviation?)` | number | A normally distributed number (default mean 0, deviation 1). |
| `NextPointInCircle(radius?)` | Vector2 | A point spread evenly inside a circle (default radius 1). |
| `NextPointInSphere(radius?)` | Vector3 | A point spread evenly inside a ball (default radius 1). |
| `NextUUID(wrapInCurlyBraces?)` | string | A version 4 UUID in upper case, in the same format as `HttpService:GenerateGUID`: `"0B5C1E5A-3D2F-4C1B-9A4E-7F2C8D9E1A3B"`, or wrapped in `{}` when `wrapInCurlyBraces` is true. Seeded generators make the same UUIDs each run; use `Random.new()` for unique ones. |
| `Noise(x, y?, z?)` | number | Smooth Perlin noise from -1 to 1 for a point; also takes a Vector3 or Vector2. The pattern depends only on the seed, not on how many numbers were drawn. Whole-number points return 0, so scale your coordinates (for example `x / 20`). |
| `FractalNoise(x, y?, z?, octaves?, persistence?, lacunarity?)` | number | Several layers of `Noise` added together (fractal Brownian motion), from -1 to 1. `octaves` defaults to 4 (1 to 16), `persistence` (how much each layer counts) to 0.5 and `lacunarity` (how much finer each layer is) to 2. With a Vector3 or Vector2 first argument, the options follow it. |

```lua
local rng = Random.new()
local loot = rng:NextWeighted({ Sword = 60, Shield = 30, Crown = 10 })
local id = rng:NextUUID()

local terrain = Random.new(99)
for x = 1, 64 do
	local height = terrain:FractalNoise(x / 32, 0, 0, 5) * 20
end
```

