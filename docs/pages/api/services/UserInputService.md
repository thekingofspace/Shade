# UserInputService

UserInputService reads keyboard, mouse and gamepad input, and controls the mouse cursor. It exists in scene trees and runs on the client.

In Studio, the game receives input during Play while the mouse is over the viewport or the viewport has focus. Click the viewport to give it focus; press Escape or click outside it to release it. Cursor locking and `CenterMouse` only work while the viewport has focus.

Positions are in pixels from the top-left corner of the game view.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| MouseBehavior | [Enum.MouseBehavior](../enums.md#mousebehavior) | `Default` | How the cursor moves. See below. |
| MouseIconEnabled | boolean | `true` | Whether the cursor is visible. `ShowMouse` and `HideMouse` set it. |
| MouseCursor | [Enum.CursorType](../enums.md#cursortype) | `Default` | The system cursor shown over the game, such as `Pointer` (the pointing finger), `Text` or `Crosshair`. `Default` is the system arrow. See [Mouse cursor](#mouse-cursor). |
| MouseIcon | AssetRef? | `nil` | A custom image cursor. Set it to `AssetService:GetAsset("cursor.png")`, or `nil` to go back to `MouseCursor`. See [Mouse cursor](#mouse-cursor). |
| MouseDeltaSensitivity | number | `1` | A sensitivity value from 0 to 10 for scripts to use. The engine does not scale `GetMouseDelta` or `InputObject.Delta` by it. |
| KeyboardEnabled | boolean | read-only | Whether a keyboard is available. The engine always reports true. |
| MouseEnabled | boolean | read-only | Whether a mouse is available. The engine always reports true. |
| GamepadEnabled | boolean | read-only | True while at least one gamepad is connected. |
| ProcessInputWhenUnfocused | boolean | `true` | When false, keyboard, mouse and gamepad input is dropped while the game window is unfocused, so scripts never see it. Popups still take clicks. |

Only ProcessInputWhenUnfocused is saved with the scene; the mouse properties are set by scripts at runtime. Studio shows UserInputService in the Explorer, below SoundService, so you can set it; nothing can be parented to it.

### MouseBehavior

- `Default`: the cursor moves freely. It is visible when `MouseIconEnabled` is true.
- `LockCenter`: the cursor is locked in place and hidden. Use `GetMouseDelta` or `InputChanged` to read movement, for example for a first-person camera.
- `LockCurrentPosition`: the cursor is locked where it is. It stays visible when `MouseIconEnabled` is true.

```lua
local UserInputService = game:GetService("UserInputService")
UserInputService.MouseBehavior = Enum.MouseBehavior.LockCenter
```

### Mouse cursor

The cursor over the game view comes from, in order:

1. The hovered (or dragged) [UISink](../gui-modifiers.md#uisink)'s `HoverCursor`, when it isn't `Default`.
2. The hovered (or dragged) [InputSinkDetector](../world.md#inputsinkdetector)'s `HoverCursor`, when it isn't `Default`.
3. `MouseIcon`, when it is set and its image has loaded.
4. `MouseCursor` (`Default` shows the system arrow).

So a button can show the pointing finger while the rest of the game shows a crosshair:

```lua
local UserInputService = game:GetService("UserInputService")
UserInputService.MouseCursor = Enum.CursorType.Crosshair

local sink = Instance.new("UISink")
sink.HoverCursor = Enum.CursorType.Pointer
sink.Parent = script.Parent.PlayButton
```

`MouseIcon` takes any image asset (PNG, JPEG, ...). Images larger than 128x128 pixels are scaled down to fit, and the click point (hotspot) is the image's center, as in Roblox. The image is decoded off the main thread; until it is ready the `MouseCursor` cursor shows. `Mouse.Icon` reads and sets the same property.

```lua
local UserInputService = game:GetService("UserInputService")
local AssetService = game:GetService("AssetService")
UserInputService.MouseIcon = AssetService:GetAsset("ui/cursor.png")
```

The cursor is only changed while the game has input: in the player always, and in Studio during Play while the viewport has focus and the mouse is over it. Elsewhere, and in Studio's edit mode, Studio's own cursor wins. How the system cursors look depends on the operating system and its cursor theme. `MouseIconEnabled = false` and `MouseBehavior = LockCenter` still hide the cursor.

## Methods

### GetMouse

```lua
UserInputService:GetMouse(): Mouse
```

Returns the [Mouse](#mouse), which reports what the cursor points at in the world.

```lua
local UserInputService = game:GetService("UserInputService")
local mouse = UserInputService:GetMouse()
print(mouse.Hit.Position, mouse.Target)
```

### ShowMouse

```lua
UserInputService:ShowMouse(): ()
```

Shows the cursor. Same as setting `MouseIconEnabled` to true.

```lua
local UserInputService = game:GetService("UserInputService")
UserInputService:ShowMouse()
```

### HideMouse

```lua
UserInputService:HideMouse(): ()
```

Hides the cursor. Same as setting `MouseIconEnabled` to false.

```lua
local UserInputService = game:GetService("UserInputService")
UserInputService:HideMouse()
```

### CenterMouse

```lua
UserInputService:CenterMouse(): ()
```

Moves the cursor to the center of the game view. Nothing happens while the game does not have input focus.

```lua
local UserInputService = game:GetService("UserInputService")
UserInputService:CenterMouse()
```

### IsKeyDown

```lua
UserInputService:IsKeyDown(keyCode: EnumKeyCode): boolean
```

Returns whether a key is held down. Takes an [Enum.KeyCode](../enums.md#keycode) item or its name as a string.

```lua
local UserInputService = game:GetService("UserInputService")
local RunService = game:GetService("RunService")

RunService.Heartbeat:BindAction("walk", function(deltaTime)
	if UserInputService:IsKeyDown(Enum.KeyCode.W) then
		workspace.Player.Position += Vector3.new(0, 0, -10 * deltaTime)
	end
end)
```

### IsMouseButtonPressed

```lua
UserInputService:IsMouseButtonPressed(button: EnumUserInputType): boolean
```

Returns whether a mouse button is held down. Pass `MouseButton1`, `MouseButton2` or `MouseButton3` from [Enum.UserInputType](../enums.md#userinputtype).

```lua
local UserInputService = game:GetService("UserInputService")
if UserInputService:IsMouseButtonPressed(Enum.UserInputType.MouseButton2) then
	print("aiming")
end
```

### GetMouseLocation

```lua
UserInputService:GetMouseLocation(): Vector2
```

Returns the cursor position in the game view.

```lua
local UserInputService = game:GetService("UserInputService")
local position = UserInputService:GetMouseLocation()
print(position.X, position.Y)
```

### GetMouseDelta

```lua
UserInputService:GetMouseDelta(): Vector2
```

Returns how far the mouse moved during the last frame. It works while the cursor is locked.

```lua
local UserInputService = game:GetService("UserInputService")
local RunService = game:GetService("RunService")

RunService.PreRender:BindAction("look", function()
	local delta = UserInputService:GetMouseDelta()
	local camera = workspace.CurrentCamera
	camera.CFrame = camera.CFrame * CFrame.Angles(0, -delta.X * 0.005, 0)
end)
```

### GetKeysPressed

```lua
UserInputService:GetKeysPressed(): { InputObject }
```

Returns an [InputObject](#inputobject) for each key held down. Only `UserInputType`, `KeyCode` and `UserInputState` are filled in.

```lua
local UserInputService = game:GetService("UserInputService")
for _, input in UserInputService:GetKeysPressed() do
	print(input.KeyCode.Name)
end
```

### GetMouseButtonsPressed

```lua
UserInputService:GetMouseButtonsPressed(): { InputObject }
```

Returns an InputObject for each mouse button held down. `UserInputType` says which button.

```lua
local UserInputService = game:GetService("UserInputService")
print(#UserInputService:GetMouseButtonsPressed(), "buttons held")
```

### GetConnectedGamepads

```lua
UserInputService:GetConnectedGamepads(): { EnumUserInputType }
```

Returns the connected gamepads as `Gamepad1` to `Gamepad8` items of [Enum.UserInputType](../enums.md#userinputtype). A new gamepad takes the lowest free slot.

```lua
local UserInputService = game:GetService("UserInputService")
for _, gamepad in UserInputService:GetConnectedGamepads() do
	print(gamepad.Name)
end
```

### GetGamepadConnected

```lua
UserInputService:GetGamepadConnected(gamepad: EnumUserInputType): boolean
```

Returns whether the gamepad in that slot is connected. Passing a type that is not a gamepad raises an error.

```lua
local UserInputService = game:GetService("UserInputService")
print(UserInputService:GetGamepadConnected(Enum.UserInputType.Gamepad1))
```

### IsGamepadButtonDown

```lua
UserInputService:IsGamepadButtonDown(gamepad: EnumUserInputType, button: EnumKeyCode): boolean
```

Returns whether a gamepad button is held down. Buttons are [Enum.KeyCode](../enums.md#keycode) items such as `ButtonA`, `ButtonR1` or `DPadUp`.

```lua
local UserInputService = game:GetService("UserInputService")
if UserInputService:IsGamepadButtonDown(Enum.UserInputType.Gamepad1, Enum.KeyCode.ButtonA) then
	print("jump")
end
```

### GetGamepadState

```lua
UserInputService:GetGamepadState(gamepad: EnumUserInputType): { InputObject }
```

Returns the gamepad's state as InputObjects: one per held button, then one each for `Thumbstick1`, `Thumbstick2`, `ButtonL2` and `ButtonR2`. A thumbstick's `Position` holds its X and Y from -1 to 1. A trigger's `Position.Z` holds how far it is pressed, from 0 to 1. Returns an empty table when the gamepad is not connected.

```lua
local UserInputService = game:GetService("UserInputService")
for _, input in UserInputService:GetGamepadState(Enum.UserInputType.Gamepad1) do
	if input.KeyCode == Enum.KeyCode.Thumbstick1 then
		print("left stick", input.Position.X, input.Position.Y)
	end
end
```

### GetLastInputType

```lua
UserInputService:GetLastInputType(): EnumUserInputType
```

Returns the type of the most recent input: `Keyboard`, a mouse button, `MouseMovement` or a gamepad. It is `None` until the first input.

```lua
local UserInputService = game:GetService("UserInputService")
if UserInputService:GetLastInputType() == Enum.UserInputType.Gamepad1 then
	print("show gamepad prompts")
end
```

## Events

`InputBegan`, `InputChanged` and `InputEnded` pass an [InputObject](#inputobject) and a boolean. The boolean is true when Studio's own interface was using the keyboard at the time, for example while you type in an editor panel during Play. Input taken by a [UISink](../gui-modifiers.md#uisink) (a focused text field, or a sink that sinks input) or by a scrolling frame does not reach these events. See [signals](../signals.md) for binding.

### InputBegan

```lua
UserInputService.InputBegan: GameBindableInput<InputObject, boolean>
```

Fires when a key, mouse button or gamepad button is pressed.

```lua
local UserInputService = game:GetService("UserInputService")
UserInputService.InputBegan:BindAction("interact", function(input, processed)
	if processed then
		return
	end
	if input.KeyCode == Enum.KeyCode.E then
		print("interact")
	end
end)
```

### InputChanged

```lua
UserInputService.InputChanged: GameBindableInput<InputObject, boolean>
```

Fires when the mouse moves (`MouseMovement`), the wheel turns (`MouseWheel`), or a gamepad thumbstick or trigger moves.

```lua
local UserInputService = game:GetService("UserInputService")
UserInputService.InputChanged:BindAction("zoom", function(input)
	if input.UserInputType == Enum.UserInputType.MouseWheel then
		local camera = workspace.CurrentCamera
		camera.FieldOfView -= input.Position.Z * 5
	end
end)
```

### InputEnded

```lua
UserInputService.InputEnded: GameBindableInput<InputObject, boolean>
```

Fires when a key, mouse button or gamepad button is released.

```lua
local UserInputService = game:GetService("UserInputService")
UserInputService.InputEnded:BindAction("release", function(input)
	if input.UserInputType == Enum.UserInputType.MouseButton1 then
		print("released left button at", input.Position.X, input.Position.Y)
	end
end)
```

### GamepadConnected

```lua
UserInputService.GamepadConnected: GameBindableInput<EnumUserInputType>
```

Fires when a gamepad connects. It passes its slot, such as `Enum.UserInputType.Gamepad1`.

```lua
local UserInputService = game:GetService("UserInputService")
UserInputService.GamepadConnected:BindAction("pad", function(gamepad)
	print(gamepad.Name, "connected")
end)
```

### GamepadDisconnected

```lua
UserInputService.GamepadDisconnected: GameBindableInput<EnumUserInputType>
```

Fires when a gamepad disconnects. It passes the slot it used.

```lua
local UserInputService = game:GetService("UserInputService")
UserInputService.GamepadDisconnected:BindAction("pad", function(gamepad)
	print(gamepad.Name, "disconnected")
end)
```

## InputObject

Describes one input. Input events pass a new InputObject each time.

| Name | Type | Description |
| --- | --- | --- |
| UserInputType | [Enum.UserInputType](../enums.md#userinputtype) | The kind of input: `Keyboard`, `MouseButton1`, `MouseMovement`, `Gamepad1` and so on. |
| KeyCode | [Enum.KeyCode](../enums.md#keycode) | The key or gamepad button. `Unknown` for mouse input. |
| UserInputState | [Enum.UserInputState](../enums.md#userinputstate) | `Begin`, `Change` or `End`. |
| Position | [Vector3](../datatypes.md#vector3) | For keyboard and mouse input, the cursor position in X and Y. For `MouseWheel`, Z is 1 when scrolling forward and -1 when scrolling back. For a thumbstick, X and Y are the stick position. For a trigger, Z is how far it is pressed. |
| Delta | [Vector3](../datatypes.md#vector3) | For `MouseMovement`, how far the mouse moved in X and Y. For `MouseWheel`, Z is the scroll amount. For thumbsticks and triggers, the change since the last event. |

### IsModifierKeyDown

```lua
InputObject:IsModifierKeyDown(modifier: "Shift" | "Ctrl" | "Alt" | "Meta"): boolean
```

Returns whether either key of that modifier (left or right) is held down right now.

```lua
local UserInputService = game:GetService("UserInputService")
UserInputService.InputBegan:BindAction("save", function(input)
	if input.KeyCode == Enum.KeyCode.S and input:IsModifierKeyDown("Ctrl") then
		print("save")
	end
end)
```

## Mouse

Returned by `GetMouse`. Every Mouse reads the same shared state. The world fields cast a ray from the current camera through the cursor, up to 10,000 studs. The ray skips fully transparent parts.

| Name | Type | Description |
| --- | --- | --- |
| Hit | [CFrame](../datatypes.md#cframe) | Where the ray hits, facing along the ray. When nothing is hit, the point 10,000 studs along the ray. |
| Origin | [CFrame](../datatypes.md#cframe) | The camera position, facing along the ray. |
| Target | [BasePart](../world.md#basepart)? | The part under the cursor, or `nil`. |
| TargetSurface | [Enum.NormalId](../enums.md#normalid) | The face of `Target` that was hit. `Top` when nothing is hit. |
| TargetFilter | Instance? | An instance the ray ignores, with its descendants. You can set it. |
| Icon | AssetRef? | The custom cursor image. Same as `UserInputService.MouseIcon`; you can set it. |
| UnitRay | [Ray](../datatypes.md#ray) | The ray from the camera through the cursor, with a length of 1. |
| X | number | Cursor X in the game view. |
| Y | number | Cursor Y in the game view. |
| ViewSizeX | number | Width of the game view. |
| ViewSizeY | number | Height of the game view. |

```lua
local UserInputService = game:GetService("UserInputService")
local mouse = UserInputService:GetMouse()
mouse.TargetFilter = workspace.Player

mouse.Button1Down:BindAction("place", function()
	local block = Instance.new("Part", workspace)
	block.Anchored = true
	block.Position = mouse.Hit.Position
end)
```

The Mouse events pass no arguments. They do not fire for input that Studio's interface was using.

### Button1Down

```lua
Mouse.Button1Down: GameBindableInput<()>
```

Fires when the left button is pressed.

```lua
local mouse = game:GetService("UserInputService"):GetMouse()
mouse.Button1Down:BindAction("shoot", function()
	print("shoot at", mouse.Target)
end)
```

### Button1Up

```lua
Mouse.Button1Up: GameBindableInput<()>
```

Fires when the left button is released.

```lua
local mouse = game:GetService("UserInputService"):GetMouse()
mouse.Button1Up:BindAction("stop", function()
	print("released")
end)
```

### Button2Down

```lua
Mouse.Button2Down: GameBindableInput<()>
```

Fires when the right button is pressed.

```lua
local mouse = game:GetService("UserInputService"):GetMouse()
mouse.Button2Down:BindAction("aim", function()
	workspace.CurrentCamera.FieldOfView = 40
end)
```

### Button2Up

```lua
Mouse.Button2Up: GameBindableInput<()>
```

Fires when the right button is released.

```lua
local mouse = game:GetService("UserInputService"):GetMouse()
mouse.Button2Up:BindAction("unaim", function()
	workspace.CurrentCamera.FieldOfView = 70
end)
```

### Move

```lua
Mouse.Move: GameBindableInput<()>
```

Fires when the mouse moves.

```lua
local mouse = game:GetService("UserInputService"):GetMouse()
mouse.Move:BindAction("hover", function()
	print(mouse.X, mouse.Y)
end)
```

### WheelForward

```lua
Mouse.WheelForward: GameBindableInput<()>
```

Fires when the wheel scrolls forward.

```lua
local mouse = game:GetService("UserInputService"):GetMouse()
mouse.WheelForward:BindAction("zoomIn", function()
	workspace.CurrentCamera.FieldOfView -= 5
end)
```

### WheelBackward

```lua
Mouse.WheelBackward: GameBindableInput<()>
```

Fires when the wheel scrolls back.

```lua
local mouse = game:GetService("UserInputService"):GetMouse()
mouse.WheelBackward:BindAction("zoomOut", function()
	workspace.CurrentCamera.FieldOfView += 5
end)
```
