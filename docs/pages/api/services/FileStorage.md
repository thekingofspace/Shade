# FileStorage

FileStorage is the project's `assets/` folder seen as an instance. It loads saved models, folders and files from disk when a script asks for them. It exists in scene trees and runs on the client.

FileStorage keeps nothing in memory. Every lookup reads the folder again, and each load returns a new copy that has no parent. In Studio, instances you put in FileStorage are saved as `assets/<Name>.shademodel`.

What a load returns depends on the entry:

| Entry | Result |
| --- | --- |
| `.shademodel` file | The saved instance tree. |
| Folder | A [FileDirectory](../instance.md#filedirectory), which has the same `LoadAsync` and `GetEntryNames` methods and an `AssetPath` property. |
| `.fbx` file | A Folder with one MeshPart per mesh and a Model named `LoadModel`. |
| Any other file | A [FileAsset](../instance.md#fileasset) whose `AssetPath` is the file's path inside `assets/`. |

Files and folders whose names start with `.` are ignored.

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
