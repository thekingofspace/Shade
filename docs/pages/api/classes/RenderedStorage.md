# RenderedStorage

RenderedStorage holds parts that are ready to draw but hidden.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **RenderedStorage**
- **Service:** get it with `game:GetService("RenderedStorage")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Game: game (client) scripts only. Each scene tree has one.

It exists in scene trees and runs on the client.

Parts inside RenderedStorage get their meshes and materials prepared like parts in Workspace, but they are not shown. Moving them into Workspace shows them without a loading delay. Parts in other services are not prepared at all.

It has the members of every [instance](../instance.md).

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on RenderedStorage too. They are listed on those pages and not repeated here. RenderedStorage adds no properties or events of its own.

## Methods

| Method | Description |
| --- | --- |
| [Preload](#preload)`(target: Instance \| AssetRef \| string): ()` | Starts preloading `target` and keeps it ready until `Unpreload`, without moving anything into RenderedStorage. |
| [PreloadAsync](#preloadasync)`(items: { Instance \| AssetRef \| string } \| Instance \| AssetRef \| string, callback: ((item: any, status: "Loaded" \| "Failed", message: string?) -> ())?, timeout: number?): boolean` | *Yields.* Preloads every item like `Preload` does, then yields until all of them are ready. |
| [Unpreload](#unpreload)`(target: Instance \| AssetRef \| string): boolean` | Stops keeping a target added with `Preload` or `PreloadAsync` ready. |
| [IsPreloaded](#ispreloaded)`(target: (Instance \| AssetRef \| string)?): boolean` | Without a target, returns `true` when nothing inside RenderedStorage or added with `Preload` is still loading. |
| [WaitForPreload](#waitforpreload)`(timeout: number?): boolean` | Yields until nothing inside RenderedStorage or added with `Preload` is still loading. |
| [GetPreloadStatus](#getpreloadstatus)`(): { Ready: number, Pending: number, Failed: number }` | Returns how many items were ready, still loading and failed at the last check (see `IsPreloaded`). |

### Preload

```lua
RenderedStorage:Preload(target: Instance | AssetRef | string): ()
```

Starts preloading `target` and keeps it ready until `Unpreload`, without moving anything into RenderedStorage. It returns at once.

- An Instance is treated as if its whole subtree were inside RenderedStorage. It is kept until `Unpreload`, until it is destroyed or until the scene ends. Use it to warm up a model that stays in [GameStorage](GameStorage.md).
- An AssetRef or an asset path (inside `assets/`) loads one asset. The file type decides what happens:

| File | What is loaded |
| --- | --- |
| Image (`png`, `jpg`, `jpeg`, `webp`, `bmp`, `tga`, `gif`, `hdr`, `exr`) | Prepared as a GUI image, for `ImageLabel.Image` with the default `ResampleMode`. Part textures use other GPU settings, so preload those with a Material, Texture or MeshPart instead. |
| `.fbx` | Every mesh in the file. Add `#Name` for one mesh. |
| Font (`ttf`, `otf`, `ttc`) | The font face. |
| Audio (`wav`, `ogg`, `mp3`, `flac`) | The decoded audio. |
| Shader (`shad`, `shadcode`) | The compiled shader and its textures. |

Other file types raise an error.

```lua
local AssetService = game:GetService("AssetService")
local RenderedStorage = game:GetService("RenderedStorage")

RenderedStorage:Preload(AssetService:GetAsset("ui/victory.png"))
RenderedStorage:Preload("models/Boss.fbx")
RenderedStorage:Preload(game:GetService("GameStorage").Boss)
```

### PreloadAsync

```lua
RenderedStorage:PreloadAsync(items: { Instance | AssetRef | string } | Instance | AssetRef | string, callback: ((item: any, status: "Loaded" | "Failed", message: string?) -> ())?, timeout: number?): boolean
```

*Yields.*

Preloads every item like `Preload` does, then yields until all of them are ready. `items` is an array, or one item on its own. An Instance counts with the assets of all its descendants.

- `callback`, when given, runs once for each item in `items`, as soon as that item has loaded (`"Loaded"`) or failed (`"Failed"`, with a `message`). It gets the item exactly as you passed it. Each call runs in its own coroutine, so it may yield. All callbacks for items that are already loaded run before `PreloadAsync` returns.
- `timeout` (seconds) stops the wait early. Items still loading then get a `"Failed"` callback with a timeout message, and loading carries on in the background.
- Returns `true` only when every item loaded. It returns `false` when an item failed (a missing file, for example), was unpreloaded while loading, or when the timeout passed.

The items stay preloaded after the call, exactly as with `Preload`, until you `Unpreload` them, destroy the instance or the scene ends. So `PreloadAsync` both gets them ready now and keeps them ready, and calling it again for the same items returns at once. Call `Unpreload` for items you only needed once, so their assets can be freed.

You can pass the callback's place to the timeout: `PreloadAsync(items, 5)` waits up to 5 seconds without a callback.

```lua
local AssetService = game:GetService("AssetService")
local RenderedStorage = game:GetService("RenderedStorage")
local GameStorage = game:GetService("GameStorage")

local items = {
	GameStorage.Boss,
	AssetService:GetAsset("ui/victory.png"),
	"audio/boss_theme.ogg",
}
local done = 0
local ready = RenderedStorage:PreloadAsync(items, function(item, status, message)
	done += 1
	loadingBar.Size = UDim2.fromScale(done / #items, 1)
	if status == "Failed" then
		warn("could not load", item, message)
	end
end, 10)

if ready then
	GameStorage.Boss:Clone().Parent = workspace
end
```

### Unpreload

```lua
RenderedStorage:Unpreload(target: Instance | AssetRef | string): boolean
```

Stops keeping a target added with `Preload` or `PreloadAsync` ready. For a `PreloadAsync` call, pass each item of the array separately. Returns `true` if it was preloaded. Its assets are dropped once nothing else uses them, and a `PreloadAsync` still waiting for it reports it as `"Failed"`.

### IsPreloaded

```lua
RenderedStorage:IsPreloaded(target: (Instance | AssetRef | string)?): boolean
```

Without a target, returns `true` when nothing inside RenderedStorage or added with `Preload` is still loading. Items that failed count as finished.

The answer comes from the last check. Checks run every frame while something is loading, a script is waiting or a script has just asked, and every 10 frames otherwise. So right after `Preload` it returns `false` until the next frame, and an instance you have just moved into RenderedStorage is only counted from the next check. `WaitForPreload` always waits for a fresh check.

With a target added by `Preload`, returns `true` when that target is ready. Any other target returns `false`.

### WaitForPreload

```lua
RenderedStorage:WaitForPreload(timeout: number?): boolean
```

Yields until nothing inside RenderedStorage or added with `Preload` is still loading. It always waits for at least one check after the call, so instances you just moved into RenderedStorage are included. Returns `true` when loading is done (items that failed count as done) and `false` when `timeout` seconds pass first.

```lua
local RenderedStorage = game:GetService("RenderedStorage")
local GameStorage = game:GetService("GameStorage")

for _, name in { "Tree", "Rock", "Fence" } do
	GameStorage[name]:Clone().Parent = RenderedStorage
end
RenderedStorage:WaitForPreload()
print("ready to place")
```

### GetPreloadStatus

```lua
RenderedStorage:GetPreloadStatus(): { Ready: number, Pending: number, Failed: number }
```

Returns how many items were ready, still loading and failed at the last check (see `IsPreloaded`). Use it for a loading bar.

```lua
local RenderedStorage = game:GetService("RenderedStorage")

while not RenderedStorage:IsPreloaded() do
	local status = RenderedStorage:GetPreloadStatus()
	print(status.Ready, "of", status.Ready + status.Pending + status.Failed)
	task.wait(0.1)
end
```

## Example

```lua
local RenderedStorage = game:GetService("RenderedStorage")

local door = RenderedStorage:FindFirstChild("Door")
if door then
	door.Parent = workspace
end
```

## See also

- [RenderedStorage guide](../services/RenderedStorage.md)
