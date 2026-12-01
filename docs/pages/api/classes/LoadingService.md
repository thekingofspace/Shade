# LoadingService

LoadingService holds Scripts that run as soon as the game opens, before the first scene loads.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **LoadingService**
- **Service:** get it with `game:GetService("LoadingService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Shared: game and server scripts. It lives in the shared tree, which is copied into the game and the server when they start.

It lives in the shared tree (`shared.shadeshared`), next to GameModuleService, and shows in Studio's Explorer with an hourglass icon.

Loading scripts keep running for the whole session. Scene switches do not stop them, so they are the place for things that must outlive a scene: [popups](PopupService.md), and [MessagingService](MessagingService.md) subscriptions that scene scripts send messages to.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on LoadingService too. They are listed on those pages and not repeated here. LoadingService adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| DefaultPath | `string` | `""` | The folder loading scripts are saved in. When empty they go to `scripts/Loading/`, mirroring the tree. |
| DeferWindow | `boolean` | `false` | When true, the game window does not open until a script calls `game:OpenWindow()`. [More](#deferwindow) |

### DeferWindow

When true, the game window does not open until a script calls `game:OpenWindow()`.

With DeferWindow off (the default), the window opens straight away, as it always has.

With DeferWindow on, the player starts without a window. Loading scripts and popups run, and the window opens when any script calls [`game:OpenWindow()`](../instance.md#openwindow). Use it for a launcher-style start: show "Game is booting up..." as a popup, load what you need, then open the window.

```lua
local PopupService = game:GetService("PopupService")

local gui = Instance.new("ScreenGui")
gui.Name = "Booting"
local label = Instance.new("TextLabel")
label.Size = UDim2.fromScale(1, 1)
label.Text = "Game is booting up..."
label.Parent = gui

local popup = PopupService:Show(gui, { Lifetime = 20 })
task.wait(3)
game:OpenWindow()
popup:Close()
```

Closing the window ends the game, even while popups are open. Studio always shows the viewport, so DeferWindow has no effect there; `game:OpenWindow()` does nothing in Studio.

## How loading scripts run

- When the game starts, every enabled Script under LoadingService runs in its own runtime, before the start scene loads. In Studio this happens when you press Play.
- The `game` they see contains the shared services (LoadingService, GameModuleService), the scene services and the hidden services (MessagingService, PopupService, MemoryService, RunService and so on). It contains no Workspace content and no scene GUI.
- They can `require` ModuleScripts from GameModuleService.
- They receive keyboard and mouse input through UserInputService, except input that GUI or popups take.
- If LoadingService holds no Scripts, no loading runtime starts.

Scripts are stored like other script services' scripts: under `scripts/Loading/` (for example `scripts/Loading/Boot.luau`), or under the service's `DefaultPath` when it is set. Server builds never include them.

Only loading scripts may use [PopupService](PopupService.md) and subscribe to [MessagingService](MessagingService.md) topics. Scene scripts hold references that are cleaned up on every scene switch, so they send messages to loading scripts instead.

## Example

```lua
local loadingService = game:GetService("LoadingService")
```

## See also

- [LoadingService guide](../services/LoadingService.md)
