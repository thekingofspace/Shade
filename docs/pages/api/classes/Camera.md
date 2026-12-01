# Camera

A point of view.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Camera**
- **Creatable:** `Instance.new("Camera")`. Studio's Insert menu lists it under World.

The camera in [Workspace](Workspace.md)'s `CurrentCamera` is the one that renders the game.

With `CameraType` set to `Freecam`, the current camera flies with the mouse and keyboard: hold the right mouse button to look around, move with W, A, S and D, go up and down with E and Q, hold Shift to go faster, and scroll to move forward or back (Shift with the wheel changes the speed). With `Scriptable`, only scripts move it.

Viewport coordinates are pixels from the top-left corner of the game view.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Camera too. They are listed on those pages and not repeated here. Camera adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CameraType | [Enum.CameraType](../enums.md#cameratype) | `Enum.CameraType.Freecam` | `Freecam` or `Scriptable`. |
| CFrame | [CFrame](../datatypes.md#cframe) | `CFrame.new(0, 8, 16, 1, 0, 0, 0, 0.894, 0.447, 0, -0.447, 0.894)` | Position and rotation. The camera looks along `CFrame.LookVector`. |
| Position | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 8, 16)` | The position part of `CFrame`. Setting it keeps the rotation. Not saved on its own. |
| FieldOfView | `number` | `70` | Vertical field of view in degrees (1 to 120). |
| ViewportSize | [Vector2](../datatypes.md#vector2) | — | Size of the game view in pixels. `GetPropertyChangedSignal("ViewportSize")` fires when it changes. *Luau only: not an instance property, so it isn't saved, shown in Properties or reported by `Changed`.* |

## Methods

| Method | Description |
| --- | --- |
| [ViewportPointToRay](#viewportpointtoray)`(x: number, y: number, depth: number?): Ray` | Returns a ray from the camera through the pixel at `x`, `y`. |
| [ScreenPointToRay](#screenpointtoray)`(x: number, y: number, depth: number?): Ray` | The same as `ViewportPointToRay`. |
| [WorldToViewportPoint](#worldtoviewportpoint)`(point: Vector3): (Vector3, boolean)` | Projects a world point into the viewport. |
| [WorldToScreenPoint](#worldtoscreenpoint)`(point: Vector3): (Vector3, boolean)` | The same as `WorldToViewportPoint`. |

### ViewportPointToRay

```lua
Camera:ViewportPointToRay(x: number, y: number, depth: number?): Ray
```

Returns a ray from the camera through the pixel at `x`, `y`. Its direction is a unit vector. `depth` moves the origin that many studs along the ray (default 0).

```lua
local size = camera.ViewportSize
local ray = camera:ViewportPointToRay(size.X / 2, size.Y / 2)
local result = workspace:Raycast(ray.Origin, ray.Direction * 500)
if result then
	print("Looking at", result.Instance.Name)
end
```

### ScreenPointToRay

```lua
Camera:ScreenPointToRay(x: number, y: number, depth: number?): Ray
```

The same as `ViewportPointToRay`.

### WorldToViewportPoint

```lua
Camera:WorldToViewportPoint(point: Vector3): (Vector3, boolean)
```

Projects a world point into the viewport. Returns a Vector3 whose `X` and `Y` are the pixel position and whose `Z` is the distance in front of the camera, plus `true` when the point is in front of the camera and inside the view.

```lua
local screen, visible = camera:WorldToViewportPoint(workspace.Flag.Position)
if visible then
	print("Flag at pixel", screen.X, screen.Y)
end
```

### WorldToScreenPoint

```lua
Camera:WorldToScreenPoint(point: Vector3): (Vector3, boolean)
```

The same as `WorldToViewportPoint`.

## Example

```lua
local camera = workspace.CurrentCamera
camera.CameraType = Enum.CameraType.Scriptable
camera.CFrame = CFrame.lookAt(Vector3.new(0, 20, 30), Vector3.zero)
camera.FieldOfView = 50
```

## See also

- [World › Camera](../world.md#camera)
- [Studio › Camera](../../studio.md#camera)
