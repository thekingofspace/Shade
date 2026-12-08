# Trail

A ribbon left behind a moving part.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Trail**
- **Creatable:** `Instance.new("Trail")`. Studio's Insert menu lists it under Rendering.
- **Parent:** Studio's Insert menu offers it inside a [BasePart](BasePart.md) or a [Bone](Bone.md).

Put it inside a [BasePart](BasePart.md) or a [Bone](Bone.md). `Point0` and `Point1` are two points in the parent's space, in studs. While the trail is enabled, every frame it samples both points in world space and lays down a new segment once either point has moved at least `MinLength` since the last one. Each segment lives for `Lifetime` seconds, so the ribbon follows the part and fades away behind it. Elsewhere (a Folder, a Model, Workspace) a trail emits nothing.

The trail follows its parent however it moves: Studio's Move and Rotate tools, scripts, physics and animations (a Bone counts with its animated pose). In Studio it also emits in edit mode, so dragging a part shows its trail. Selecting a trail draws its two points (Point0 green, Point1 red) and the line between them.

`Color`, `Transparency` and `WidthScale` are sequences read along each segment's age: time 0 is the newest end at the part, time 1 is the oldest end, which is about to expire. `WidthScale` scales the ribbon around the middle of the two points.

The ribbon is drawn only on the client. It has no collisions and is never hit by raycasts, clicks or area queries. A trail costs nothing while it is disabled and empty, and almost nothing while its part is still: the mesh is only rebuilt while some segment is visible. `LightManager.TrailsEnabled = false` turns every trail off at once and frees their meshes.

A trail keeps at most 1024 points. Points are only added when the part has moved `MinLength`, and at most one per frame, so this is reached only with long lifetimes at high frame rates. Past it, the oldest points are dropped and the tail gets shorter.

Teleporting a part draws a long streak from the old position to the new one. Disable the trail before moving the part, or call `Clear` after it.

When an `.rbxm`, `.rbxmx`, `.rbxl` or `.rbxlx` file is imported, a Trail whose `Attachment0` and `Attachment1` sit on the same part moves into that part and takes the attachments' positions as `Point0` and `Point1`. The attachments themselves are left out. Exporting a trail to `.rbxm` or `.rbxmx` makes two Attachments in its part.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Trail too. They are listed on those pages and not repeated here. Trail adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Point0 | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0.5, 0)` | First edge of the ribbon, in the parent's space. |
| Point1 | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, -0.5, 0)` | Second edge of the ribbon, in the parent's space. |
| Enabled | `boolean` | `true` | When `false`, no new segments are made and the ribbon stops following the part. Existing segments still fade out over their lifetime. Turning it back on starts a new ribbon instead of joining the old one. |
| Lifetime | `number` | `2` | Seconds each segment stays (0.01 to 20). |
| MinLength | `number` | `0.1` | How far, in studs, either point must move before a new segment is made. 0 makes one every frame the part moves. The newest stretch, from the last segment to the part, is always drawn. |
| MaxLength | `number` | `0` | Longest the ribbon can get, in studs. The tail is cut off past it. 0 means no limit. |
| WidthScale | [NumberSequence](../datatypes.md#numbersequence) | `NumberSequence.new(1)` | Width along the ribbon's age, as a multiple of the distance between the two points. |
| Color | [ColorSequence](../datatypes.md#colorsequence) | `ColorSequence.new(Color3.fromRGB(255, 255, 255))` | Color along the ribbon's age. |
| Transparency | [NumberSequence](../datatypes.md#numbersequence) | `NumberSequence.new(0.5)` | Transparency along the ribbon's age. 0 is opaque, 1 is invisible. |
| FaceCamera | `boolean` | `false` | When `true`, the ribbon turns to face the camera instead of spanning the two points. Its width is still the distance between them. Use it for streaks that should look the same from every side, like tracers. |
| LightEmission | `number` | `0` | How the ribbon blends with what is behind it. 0 is normal alpha blending; 1 is fully additive, which brightens what is behind it like fire or magic. |
| LightInfluence | `number` | `0` | How much scene lighting affects the ribbon (0 to 1). At 0 the ribbon shows its own color at full brightness; at 1 it is lit like a part. |
| Brightness | `number` | `1` | Multiplies the ribbon's own light while `LightInfluence` is below 1. Above 1 it can make the ribbon bloom. |
| Texture | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | An image drawn along the ribbon. Its alpha multiplies the ribbon's transparency. Pick it in the Assets panel, or set it from Luau with `AssetService:GetAsset`. |
| TextureLength | `number` | `1` | How the texture repeats, depending on `TextureMode`. |
| TextureMode | [Enum.TextureMode](../enums.md#texturemode) | `Enum.TextureMode.Stretch` | How the texture is laid along the ribbon: [More](#texturemode) |

### TextureMode

How the texture is laid along the ribbon:

- **Stretch**: the texture repeats `TextureLength` times over the ribbon's lifetime, from the newest end to the oldest.
- **Wrap**: the texture repeats every `TextureLength` studs, measured from the part, so the pattern moves with the part.
- **Static**: the texture repeats every `TextureLength` studs and stays where it was laid down, so the ribbon reveals it as the part moves.

## Methods

| Method | Description |
| --- | --- |
| [Clear](#clear)`(): ()` | Removes every segment at once. |

### Clear

```lua
Trail:Clear(): ()
```

Removes every segment at once. The ribbon starts again from the part on the next frame.

## Example

A sword that swings around its hilt every second, leaving a glowing arc:

```lua
local RunService = game:GetService("RunService")
local TweenService = game:GetService("TweenService")

local sword = workspace.Sword
local hilt = sword.CFrame * CFrame.new(0, -2, 0)
local grip = hilt:Inverse() * sword.CFrame

local trail = Instance.new("Trail")
trail.Point0 = Vector3.new(0, -1, 0)
trail.Point1 = Vector3.new(0, 2, 0)
trail.Lifetime = 0.3
trail.MinLength = 0.05
trail.Color = ColorSequence.new(Color3.fromRGB(255, 245, 210), Color3.fromRGB(255, 110, 40))
trail.Transparency = NumberSequence.new(0.1, 1)
trail.WidthScale = NumberSequence.new(1, 0.4)
trail.LightEmission = 1
trail.Brightness = 2
trail.Enabled = false
trail.Parent = sword

local function swing()
	local started = os.clock()
	trail.Enabled = true
	RunService.Heartbeat:BindAction("swing", function()
		local alpha = math.min((os.clock() - started) / 0.25, 1)
		local eased = TweenService:GetValue(alpha, Enum.EasingStyle.Quad, Enum.EasingDirection.Out)
		sword.CFrame = hilt * CFrame.Angles(0, 0, math.rad(75 - 150 * eased)) * grip
		if alpha >= 1 then
			RunService.Heartbeat:UnbindAction("swing")
			trail.Enabled = false
		end
	end)
end

while true do
	swing()
	task.wait(1)
	sword.CFrame = hilt * CFrame.Angles(0, 0, math.rad(75)) * grip
end
```

A tracer that always faces the camera and wipes itself when the bullet is recycled:

```lua
local bullet = workspace.Bullet
local tracer = Instance.new("Trail")
tracer.Point0 = Vector3.new(0, 0, -0.15)
tracer.Point1 = Vector3.new(0, 0, 0.15)
tracer.FaceCamera = true
tracer.Lifetime = 0.15
tracer.MinLength = 0
tracer.Transparency = NumberSequence.new(0, 1)
tracer.LightEmission = 1
tracer.Parent = bullet

local function fire(from, velocity)
	tracer.Enabled = false
	bullet.Position = from
	tracer:Clear()
	tracer.Enabled = true
	bullet.AssemblyLinearVelocity = velocity
end
```

## See also

- [World › Trail](../world.md#trail)
