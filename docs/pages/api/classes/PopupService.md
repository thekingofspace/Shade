# PopupService

PopupService shows notifications in their own small borderless windows, outside the game window.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **PopupService**
- **Service:** get it with `game:GetService("PopupService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Game: game (client) scripts only. Each scene tree has one.
- **Hidden:** Studio's Explorer doesn't show it.

Use them for messages that matter even when the player is in another app, such as "Match found" or "Game started". It is hidden and exists on the client.

Only [LoadingService](LoadingService.md) scripts can use PopupService. Any other script gets an error. Scene scripts send a message to a loading script with [MessagingService:PostSerial](../services/MessagingService.md#postserial), and the loading script shows the popup from a SubscribeSerial handler.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on PopupService too. They are listed on those pages and not repeated here. PopupService adds no properties or events of its own.

## Methods

| Method | Description |
| --- | --- |
| [Show](#show)`(gui: ScreenGui, options: { Id: string?, Position: Vector2?, Size: Vector2?, Lifetime: number? }?): Popup` | Shows `gui` as a popup and returns a [Popup](../services/PopupService.md#popup). |
| [CloseAll](#closeall)`(): ()` | Closes every open and queued popup. |
| [GetOpenCount](#getopencount)`(): number` | Returns how many popups are open (0 to 3), not counting queued ones. |
| [GetPopup](#getpopup)`(id: string): Popup?` | Returns the open or queued popup with this Id. |
| [GetPopups](#getpopups)`(): { Popup }` | Returns every open and queued popup, open ones first. |
| [ClosePopup](#closepopup)`(id: string): boolean` | Closes the popup with this Id. |

### Show

```lua
PopupService:Show(gui: ScreenGui, options: { Id: string?, Position: Vector2?, Size: Vector2?, Lifetime: number? }?): Popup
```

Shows `gui` as a popup and returns a [Popup](../services/PopupService.md#popup). The ScreenGui is taken out of its parent. If the 3 open slots are full, the popup waits in the queue.

| Option | Default | Description |
| --- | --- | --- |
| Id | `popup_<number>` | A name for the popup. Showing another popup with the same Id closes the old one first. |
| Position | bottom-right stack | Top-left corner, in pixels from the top-left of the primary monitor. |
| Size | `(360, 120)` | Window size in pixels, from 16 to 4096 on each axis. |
| Lifetime | `60` | Seconds before the popup closes. Clamped to 60; must be greater than 0. The timer starts when the popup opens, not while it is queued. |

```lua
local PopupService = game:GetService("PopupService")

local gui = Instance.new("ScreenGui")
local frame = Instance.new("Frame")
frame.Size = UDim2.fromScale(1, 1)
frame.BackgroundColor3 = Color3.fromRGB(30, 36, 52)
frame.Parent = gui

local close = Instance.new("TextLabel")
close.Size = UDim2.fromOffset(32, 32)
close.Position = UDim2.new(1, -40, 0, 8)
close.Text = "X"
close.Parent = frame
local sink = Instance.new("UISink")
sink.Parent = close

local popup = PopupService:Show(gui, { Id = "match", Lifetime = 30 })
sink.Activated:BindAction("close", function()
	popup:Close()
end)
```

### CloseAll

```lua
PopupService:CloseAll(): ()
```

Closes every open and queued popup.

### GetOpenCount

```lua
PopupService:GetOpenCount(): number
```

Returns how many popups are open (0 to 3), not counting queued ones.

### GetPopup

```lua
PopupService:GetPopup(id: string): Popup?
```

Returns the open or queued popup with this Id.

### GetPopups

```lua
PopupService:GetPopups(): { Popup }
```

Returns every open and queued popup, open ones first.

### ClosePopup

```lua
PopupService:ClosePopup(id: string): boolean
```

Closes the popup with this Id. Returns false if there is none.

## How popups behave

- A popup shows a live ScreenGui. Change the GUI while the popup is open to animate it.
- At most **3** popups are open at a time. More popups wait in a queue and open in order as others close.
- Each popup has a lifetime: 60 seconds by default and at most 60. When it runs out, the popup closes.
- Popups stay open across scene switches.
- Closing a popup destroys its ScreenGui and fires `Closed`.
- GUI in a popup takes input like GUI in the game: a [UISink](UISink.md) makes a close button work. Clicks on a popup never reach the game.
- Sounds inside the popup's ScreenGui play even when the game window is unfocused, and even when [SoundService.PlayWhenUnfocused](SoundService.md) is off.
- With no position given, popups stack up from the bottom-right corner of the primary monitor.

**Wayland:** compositors on Wayland choose where windows go and do not allow always-on-top windows, so `Position` is ignored there and popups can end up behind other windows. Positioning and always-on-top work on Windows and X11.

## Popup

| Member | Type | Description |
| --- | --- | --- |
| Id | string | The Id given to `Show`, or a generated `popup_<number>`. |
| ScreenGui | ScreenGui | The GUI the popup shows. |
| Lifetime | number | The lifetime in seconds, after clamping. |
| Closed | [GameBindableInput](../signals.md) | Fires once when the popup closes for any reason. |
| `Close()` | boolean | Closes the popup. Returns false if it was already closed. |
| `IsOpen()` | boolean | True while the popup's window is showing. |
| `IsQueued()` | boolean | True while it waits for a free slot. |

## Example

```lua
local popupService = game:GetService("PopupService")
```

## See also

- [PopupService guide](../services/PopupService.md)
