# UserInputService

UserInputService reads keyboard, mouse and gamepad input, and controls the mouse cursor.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **UserInputService**
- **Service:** get it with `game:GetService("UserInputService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Game: game (client) scripts only. Each scene tree has one.
- **Holds no children:** Studio doesn't insert other instances into it.

It exists in scene trees and runs on the client.

In Studio, the game receives input during Play while the mouse is over the viewport or the viewport has focus. Click the viewport to give it focus; press Escape or click outside it to release it. Cursor locking and `CenterMouse` only work while the viewport has focus.

Positions are in pixels from the top-left corner of the game view.

Only ProcessInputWhenUnfocused is saved with the scene; the mouse properties are set by scripts at runtime. Studio shows UserInputService in the Explorer, below SoundService, so you can set it; nothing can be parented to it.

`InputBegan`, `InputChanged` and `InputEnded` pass an [InputObject](../services/UserInputService.md#inputobject) and a boolean. The boolean is true when Studio's own interface was using the keyboard at the time, for example while you type in an editor panel during Play. Input taken by a [UISink](UISink.md) (a focused text field, or a sink that sinks input) or by a scrolling frame does not reach these events. See [signals](../signals.md) for binding.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on UserInputService too. They are listed on those pages and not repeated here.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| ProcessInputWhenUnfocused | `boolean` | `true` | When false, keyboard, mouse and gamepad input is dropped while the game window is unfocused, so scripts never see it. Popups still take clicks. |
| MouseBehavior | [Enum.MouseBehavior](../enums.md#mousebehavior) | `Enum.MouseBehavior.Default` | How the cursor moves. [More](#mousebehavior) *Not saved.* |
| MouseIconEnabled | `boolean` | `true` | Whether the cursor is visible. `ShowMouse` and `HideMouse` set it. *Not saved.* |
| MouseCursor | [Enum.CursorType](../enums.md#cursortype) | `Enum.CursorType.Default` | The system cursor shown over the game, as an [Enum.CursorType](../enums.md#cursortype) item: `Pointer` (the pointing finger), `Text` (I-beam), `Crosshair`, `Move`, `Grab`/`Grabbing`, `Wait`, `NotAllowed`, the resize arrows and more. `Default` shows the system arrow. A hovered [UISink](UISink.md) or [InputSinkDetector](InputSinkDetector.md) with its own `HoverCursor` wins over it. [More](#mousecursor) *Not saved.* |
| MouseIcon | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | A custom image cursor, as an AssetRef (`AssetService:GetAsset("ui/cursor.png")`), or `nil`. While it is set and loaded it replaces `MouseCursor`; hovered sinks and detectors with a `HoverCursor` still win. Images larger than 128x128 pixels are scaled down, and the hotspot (the click point) is the image's center, as in Roblox. The image is decoded off the main thread; `MouseCursor` shows until it is ready. `Mouse.Icon` is the same property. [More](#mouseicon) *Not saved.* |
| MouseDeltaSensitivity | `number` | `1` | A sensitivity value from 0 to 10 for scripts to use. The engine does not scale `GetMouseDelta` or `InputObject.Delta` by it. *Not saved.* |
| KeyboardEnabled | `boolean` | `true` | Whether a keyboard is available. The engine always reports true. *Read only.* *Not saved.* |
| MouseEnabled | `boolean` | `true` | Whether a mouse is available. The engine always reports true. *Read only.* *Not saved.* |
| GamepadEnabled | `boolean` | `false` | True while at least one gamepad is connected. *Read only.* *Not saved.* |

### MouseBehavior

How the cursor moves.

- `Default`: the cursor moves freely. It is visible when `MouseIconEnabled` is true.
- `LockCenter`: the cursor is locked in place and hidden. Use `GetMouseDelta` or `InputChanged` to read movement, for example for a first-person camera.
- `LockCurrentPosition`: the cursor is locked where it is. It stays visible when `MouseIconEnabled` is true.

```lua
local UserInputService = game:GetService("UserInputService")
UserInputService.MouseBehavior = Enum.MouseBehavior.LockCenter
```

### MouseCursor

The system cursor shown over the game, as an [Enum.CursorType](../enums.md#cursortype) item: `Pointer` (the pointing finger), `Text` (I-beam), `Crosshair`, `Move`, `Grab`/`Grabbing`, `Wait`, `NotAllowed`, the resize arrows and more. `Default` shows the system arrow. A hovered [UISink](UISink.md) or [InputSinkDetector](InputSinkDetector.md) with its own `HoverCursor` wins over it.

The cursor is only changed while the game has input: always in the player, and during Play in Studio while the viewport has focus and the mouse is over it. In edit mode Studio's own cursor wins. How each cursor looks depends on the system's cursor theme.

```lua
local UserInputService = game:GetService("UserInputService")
UserInputService.MouseCursor = Enum.CursorType.Crosshair
```

### MouseIcon

A custom image cursor, as an AssetRef (`AssetService:GetAsset("ui/cursor.png")`), or `nil`. While it is set and loaded it replaces `MouseCursor`; hovered sinks and detectors with a `HoverCursor` still win. Images larger than 128x128 pixels are scaled down, and the hotspot (the click point) is the image's center, as in Roblox. The image is decoded off the main thread; `MouseCursor` shows until it is ready. `Mouse.Icon` is the same property.

```lua
local UserInputService = game:GetService("UserInputService")
local AssetService = game:GetService("AssetService")
UserInputService.MouseIcon = AssetService:GetAsset("ui/cursor.png")
```

## Methods

| Method | Description |
| --- | --- |
| [GetMouse](#getmouse)`(): Mouse` | Returns the [Mouse](../services/UserInputService.md#mouse), which reports what the cursor points at in the world. |
| [ShowMouse](#showmouse)`(): ()` | Shows the cursor. |
| [HideMouse](#hidemouse)`(): ()` | Hides the cursor. |
| [CenterMouse](#centermouse)`(): ()` | Moves the cursor to the center of the game view. |
| [IsKeyDown](#iskeydown)`(keyCode: EnumKeyCode): boolean` | Returns whether a key is held down. |
| [IsMouseButtonPressed](#ismousebuttonpressed)`(button: EnumUserInputType): boolean` | Returns whether a mouse button is held down. |
| [GetMouseLocation](#getmouselocation)`(): Vector2` | Returns the cursor position in the game view. |
| [GetMouseDelta](#getmousedelta)`(): Vector2` | Returns how far the mouse moved during the last frame. |
| [GetKeysPressed](#getkeyspressed)`(): { InputObject }` | Returns an [InputObject](../services/UserInputService.md#inputobject) for each key held down. |
| [GetMouseButtonsPressed](#getmousebuttonspressed)`(): { InputObject }` | Returns an InputObject for each mouse button held down. |
| [GetConnectedGamepads](#getconnectedgamepads)`(): { EnumUserInputType }` | Returns the connected gamepads as `Gamepad1` to `Gamepad8` items of [Enum.UserInputType](../enums.md#userinputtype). |
| [GetGamepadConnected](#getgamepadconnected)`(gamepad: EnumUserInputType): boolean` | Returns whether the gamepad in that slot is connected. |
| [IsGamepadButtonDown](#isgamepadbuttondown)`(gamepad: EnumUserInputType, button: EnumKeyCode): boolean` | Returns whether a gamepad button is held down. |
| [GetGamepadState](#getgamepadstate)`(gamepad: EnumUserInputType): { InputObject }` | Returns the gamepad's state as InputObjects: one per held button, then one each for `Thumbstick1`, `Thumbstick2`, `ButtonL2` and `ButtonR2`. |
| [GetLastInputType](#getlastinputtype)`(): EnumUserInputType` | Returns the type of the most recent input: `Keyboard`, a mouse button, `MouseMovement` or a gamepad. |

### GetMouse

```lua
UserInputService:GetMouse(): Mouse
```

Returns the [Mouse](../services/UserInputService.md#mouse), which reports what the cursor points at in the world.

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

Returns an [InputObject](../services/UserInputService.md#inputobject) for each key held down. Only `UserInputType`, `KeyCode` and `UserInputState` are filled in.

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

| Event | Handler receives | Description |
| --- | --- | --- |
| [InputBegan](#inputbegan) | `input: InputObject, processed: boolean` | Fires when a key, mouse button or gamepad button is pressed. |
| [InputChanged](#inputchanged) | `input: InputObject, processed: boolean` | Fires when the mouse moves (`MouseMovement`), the wheel turns (`MouseWheel`), or a gamepad thumbstick or trigger moves. |
| [InputEnded](#inputended) | `input: InputObject, processed: boolean` | Fires when a key, mouse button or gamepad button is released. |
| [GamepadConnected](#gamepadconnected) | `gamepad: EnumUserInputType` | Fires when a gamepad connects. |
| [GamepadDisconnected](#gamepaddisconnected) | `gamepad: EnumUserInputType` | Fires when a gamepad disconnects. |

### InputBegan

```lua
UserInputService.InputBegan: GameBindableInput<InputObject, boolean>
```

The handler receives `input: InputObject, processed: boolean`.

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

The handler receives `input: InputObject, processed: boolean`.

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

The handler receives `input: InputObject, processed: boolean`.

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

The handler receives `gamepad: EnumUserInputType`.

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

The handler receives `gamepad: EnumUserInputType`.

Fires when a gamepad disconnects. It passes the slot it used.

```lua
local UserInputService = game:GetService("UserInputService")
UserInputService.GamepadDisconnected:BindAction("pad", function(gamepad)
	print(gamepad.Name, "disconnected")
end)
```

## Example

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

UserInputService.MouseBehavior = Enum.MouseBehavior.LockCenter
print("Shift held:", UserInputService:IsKeyDown(Enum.KeyCode.LeftShift))
```

## See also

- [UserInputService guide](../services/UserInputService.md)
