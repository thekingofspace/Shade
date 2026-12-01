A point of view.

The camera in [Workspace](Workspace.md)'s `CurrentCamera` is the one that renders the game.

With `CameraType` set to `Freecam`, the current camera flies with the mouse and keyboard: hold the right mouse button to look around, move with W, A, S and D, go up and down with E and Q, hold Shift to go faster, and scroll to move forward or back (Shift with the wheel changes the speed). With `Scriptable`, only scripts move it.

Viewport coordinates are pixels from the top-left corner of the game view.

## Properties

### CameraType

`Freecam` or `Scriptable`.

### CFrame

Position and rotation. The camera looks along `CFrame.LookVector`.

### Position

The position part of `CFrame`. Setting it keeps the rotation. Not saved on its own.

### FieldOfView

Vertical field of view in degrees (1 to 120).

### ViewportSize

Size of the game view in pixels. `GetPropertyChangedSignal("ViewportSize")` fires when it changes.

## Methods

### ViewportPointToRay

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

The same as `ViewportPointToRay`.

### WorldToViewportPoint

Projects a world point into the viewport. Returns a Vector3 whose `X` and `Y` are the pixel position and whose `Z` is the distance in front of the camera, plus `true` when the point is in front of the camera and inside the view.

```lua
local screen, visible = camera:WorldToViewportPoint(workspace.Flag.Position)
if visible then
	print("Flag at pixel", screen.X, screen.Y)
end
```

### WorldToScreenPoint

The same as `WorldToViewportPoint`.

## Example

```lua
local camera = workspace.CurrentCamera
camera.CameraType = Enum.CameraType.Scriptable
camera.CFrame = CFrame.lookAt(Vector3.new(0, 20, 30), Vector3.zero)
camera.FieldOfView = 50
```
