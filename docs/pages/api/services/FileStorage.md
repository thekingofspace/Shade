# FileStorage

FileStorage is an instance tree like Workspace or [GameStorage](GameStorage.md): in Studio you put models, folders and any other instances in it, and scripts get them back. The difference is that none of it is loaded. Its contents stay on disk, and every time a script accesses an instance inside FileStorage, it is read from disk again. That makes access slower than GameStorage, but FileStorage costs no memory however much it holds.

FileStorage holds instances, not assets. An instance inside it can use assets (a MeshPart's mesh, an ImageLabel's image, a Sound's file), but those aren't loaded either. They load only when a copy is actually drawn or played.

Each access returns a new copy with no parent. In Studio, each child of FileStorage is saved as `assets/<Name>.shademodel`. FileStorage exists in scene trees and runs on the client; the server has no storage services.

Because those files live in `assets/`, a lookup can also reach other files there:



| Entry | Result |
| --- | --- |
| `.shademodel` file | The saved instance tree. |
| Folder | A [FileDirectory](../instance.md#filedirectory), which has the same `LoadAsync` and `GetEntryNames` methods and an `AssetPath` property. |
| `.fbx` file | A Folder with one MeshPart per mesh, a Model named `LoadModel` and an Animation per animation clip. See [Loading FBX files from scripts](../../models.md#loading-fbx-files-from-scripts). |
| Any other file | A [FileAsset](../instance.md#fileasset) whose `AssetPath` is the file's path inside `assets/`. |

Files and folders whose names start with `.` are ignored.

A loaded copy is only the instance tree. Its meshes, textures and sounds are loaded when the copy is first drawn or played, so a model parented straight into Workspace appears a few frames later. To show it at once, put it in [RenderedStorage](RenderedStorage.md) (or pass it to `RenderedStorage:PreloadAsync`) first. To keep models in memory without reading the disk each time, use [GameStorage](GameStorage.md).

Indexing FileStorage (`FileStorage.Name`) and `FindFirstChild` also read the entry from disk every time. Indexing can't pause a script, so the read happens right away and holds up the frame while a big model or mesh file loads. `LoadAsync` and `WaitForChild` read from disk every time too, but on a background thread, so only the calling script waits. Use them for anything large.

## Methods

### LoadAsync

```lua
FileStorage:LoadAsync(name: string): Instance?
```

Loads an entry by name and returns a new copy of it, or `nil` if there is no such entry. The name can be the file name with or without its extension. On FileStorage itself you can also pass a path inside `assets/`, such as `"props/Crate.shademodel"`. The calling script yields while the file is read on a background thread.

```lua
local FileStorage = game:GetService("FileStorage")

local crate = FileStorage:LoadAsync("Crate")
if crate then
	crate.Parent = workspace
end
```

### GetEntryNames

```lua
FileStorage:GetEntryNames(): { string }
```

Returns the names of the files and folders directly inside this folder. File names have their extension removed.

```lua
local FileStorage = game:GetService("FileStorage")

for _, name in FileStorage:GetEntryNames() do
	print(name)
end

local levels = FileStorage:LoadAsync("Levels")
if levels then
	print(#levels:GetEntryNames(), "entries in Levels")
end
```

## Storage services compared

| | FileStorage | [GameStorage](GameStorage.md) | [RenderedStorage](RenderedStorage.md) |
| --- | --- | --- | --- |
| Where the instances are | On disk, in `assets/` | In memory | In memory |
| Saved in | `assets/<Name>.shademodel` | The scene file | The scene file |
| Getting a copy | `LoadAsync` reads the disk every time | `Clone`, instant | `Clone`, instant |
| Meshes, textures, fonts and sounds | Not loaded | Not loaded | Loaded and kept ready to draw |
| Shown | No | No | No |
| Behaviours | Not in the game tree | Don't run | Run |
| Exists on | Client | Client | Client |
| Use it for | Large collections loaded now and then | Many models kept for quick copies | What will appear in the next moments |
