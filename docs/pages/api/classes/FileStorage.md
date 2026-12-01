# FileStorage

An instance tree whose contents stay on disk: nothing in it is loaded, and every access reads the instance from disk again.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **FileStorage**
- **Service:** get it with `game:GetService("FileStorage")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Game: game (client) scripts only. Each scene tree has one.

FileStorage works like any other instance tree. In Studio you put models, folders and other instances in it, and scripts get them back. Because none of it is loaded, access is slower than [GameStorage](GameStorage.md), but FileStorage costs no memory however much it holds. It holds instances, not assets: instances inside can use assets, but those load only when a copy is drawn or played.

Each access returns a new copy with no parent. In Studio, each child is saved as `assets/<Name>.shademodel`. It exists in scene trees and runs on the client; the server has no storage services.

What a load returns depends on the entry:

| Entry | Result |
| --- | --- |
| `.shademodel` file | The saved instance tree. |
| Folder | A [FileDirectory](FileDirectory.md), which has the same `LoadAsync` and `GetEntryNames` methods and an `AssetPath` property. |
| `.fbx` file | A Folder with one MeshPart per mesh and a Model named `LoadModel`. |
| Any other file | A [FileAsset](FileAsset.md) whose `AssetPath` is the file's path inside `assets/`. |

Files and folders whose names start with `.` are ignored.

Indexing FileStorage (`FileStorage.Name`) and `FindFirstChild` also read the entry from disk every time. Indexing can't pause a script, so the read happens right away and holds up the frame while a big model or mesh file loads. `LoadAsync` and `WaitForChild` read from disk every time too, but on a background thread, so only the calling script waits. Use them for anything large.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on FileStorage too. They are listed on those pages and not repeated here. FileStorage adds no properties or events of its own.

## Methods

| Method | Description |
| --- | --- |
| [LoadAsync](#loadasync)`(name: string): Instance?` | *Yields.* Loads an entry by name and returns a new copy of it, or `nil` if there is no such entry. |
| [GetEntryNames](#getentrynames)`(): { string }` | Returns the names of the files and folders directly inside this folder. |

### LoadAsync

```lua
FileStorage:LoadAsync(name: string): Instance?
```

*Yields.*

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

## Example

```lua
local fileStorage = game:GetService("FileStorage")
```

## See also

- [FileStorage guide](../services/FileStorage.md)
