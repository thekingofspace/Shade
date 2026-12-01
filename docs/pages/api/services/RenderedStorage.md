# RenderedStorage

RenderedStorage holds instances that are ready to draw but hidden. It exists in scene trees and runs on the client.

Everything inside RenderedStorage is preloaded and kept loaded while it stays there. Moving or cloning an instance from RenderedStorage into [Workspace](Workspace.md) or [GameUI](GameUI.md) shows it in the same frame, with no pop-in, because the copy uses the assets that are already loaded. Instances in other services (except Workspace and GameUI, which load what they show) are not prepared at all.

What gets preloaded:

| Instance | What is kept ready |
| --- | --- |
| Part, MeshPart | The part's material, colors and shape. Parts get a hidden copy in the renderer, so moving them into Workspace only makes it visible. |
| MeshPart | The FBX mesh: read from disk, uploaded to the GPU and kept in memory, so physics and raycasts can use it at once. Its collider is built in the background. |
| MeshPart, Material, Texture | `TextureId` and every map (color, normal, roughness, metalness, emissive, occlusion, height), decoded and uploaded to the GPU. Textured parts also get their tiled mesh for their size. |
| Material, Shadable, EffectMedium, EffectMedium2D | The shader is compiled and its textures, including `SetTexture` overrides, are uploaded. |
| ImageLabel and other image GUI objects | `Image`, decoded and uploaded with the object's `ResampleMode`. |
| TextLabel and other text GUI objects | A custom `FontFace` font. |
| Sound, SoundEmitter | The `SoundId` audio, decoded and kept in memory. |

Removing an instance from RenderedStorage releases what it held. Assets that nothing else uses are then dropped as usual: textures about 600 frames after their last use, meshes about 900 frames after.

## What stays in memory

An asset's GPU and CPU copies (textures, meshes, compiled shader materials, decoded audio, fonts) stay loaded only while something uses them. Anything else is freed after a short grace period and loaded again the next time it is needed. "Uses" means one of these:

- **Drawn or simulated.** A part in [Workspace](Workspace.md), a visible GUI object under [GameUI](GameUI.md) or a part, a playing sound. Parts that are only off-screen keep their assets.
- **Inside RenderedStorage.** Everything in it is kept ready, as described above.
- **Preloaded.** Anything added with `Preload` or `PreloadAsync`, until `Unpreload`.

What is not kept:

| Not kept | When it is freed |
| --- | --- |
| Instances in [GameStorage](GameStorage.md), and instances out of the tree (`Parent = nil`) | Their meshes are released about 10 seconds after no part in a Workspace uses the same mesh. [FileStorage](FileStorage.md) holds nothing: its instances only exist while a script has a copy. |
| GUI objects with `Visible = false`, or inside one | Their images are released at once and the texture is freed about 600 frames later if nothing else shows it. |
| Custom fonts no text uses | About 1200 frames after their last use. |
| Sounds that are not playing | The decoded audio is freed 20 seconds after the sound stops (the file is read once to learn `TimeLength`). Playing it again decodes it again, so preload sounds you need to start instantly. |
| Model files (`.fbx`) | The decoded file is kept 10 seconds after its meshes were last requested. The meshes you use stay. |
| Shader graphs | When a shader file changes, the old compiled version is released. |

The grace periods keep a quick toggle (hiding and showing a GUI, stopping and replaying a sound) from loading the same file again. Use RenderedStorage or `Preload` for anything that must appear without a delay.

Preloading works in Studio's edit mode too, for the scene being edited. During Play it works on the play session's RenderedStorage. In a client without a renderer the preload methods return at once.

Behaviours on instances in RenderedStorage run like anywhere else in the game. Keep templates with behaviours in [GameStorage](GameStorage.md), or set their `Awake` to false.

```lua
local RenderedStorage = game:GetService("RenderedStorage")

local door = RenderedStorage:FindFirstChild("Door")
if door then
	door.Parent = workspace
end
```

## Methods

The methods below wait for, or add to, what RenderedStorage keeps ready. The status counts items: each part, GUI object with an image or font, material, shader object, sound and preloaded asset counts once.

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
RenderedStorage:PreloadAsync(
	items: { Instance | AssetRef | string } | Instance | AssetRef | string,
	callback: ((item: any, status: "Loaded" | "Failed", message: string?) -> ())?,
	timeout: number?
): boolean
```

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

## Compared with AssetService and FileStorage

- [AssetService](AssetService.md) `GetAsset` only makes a reference. `LoadAsync` reads a file's raw bytes into the asset store for scripts to read. Neither decodes, uploads or prepares anything for drawing.
- [FileStorage](FileStorage.md) `LoadAsync` reads a saved model from disk and returns a new copy. Its meshes and images are only loaded when the copy is drawn, so it pops in after a few frames unless you preload it first.
- RenderedStorage decodes and uploads the assets so the renderer can draw them at once.

## Storage services compared

| | [FileStorage](FileStorage.md) | [GameStorage](GameStorage.md) | RenderedStorage |
| --- | --- | --- | --- |
| Where the instances are | On disk, in `assets/` | In memory | In memory |
| Saved in | `assets/<Name>.shademodel` | The scene file | The scene file |
| Getting a copy | `LoadAsync` reads the disk every time | `Clone`, instant | `Clone`, instant |
| Meshes, textures, fonts and sounds | Not loaded | Not loaded | Loaded and kept ready to draw |
| Shown | No | No | No |
| Behaviours | Not in the game tree | Don't run | Run |
| Exists on | Client | Client | Client |
| Use it for | Large collections loaded now and then | Many models kept for quick copies | What will appear in the next moments |
