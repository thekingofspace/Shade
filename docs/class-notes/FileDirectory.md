A folder inside `assets/`, returned when you look up a directory in [FileStorage](FileStorage.md) or in another FileDirectory.

Nothing is kept in memory: every lookup reads the disk and returns a new instance. An entry's name is the file name without its extension; the full file name also works. What a lookup returns depends on the entry:

| Entry | Result |
| --- | --- |
| A folder | A `FileDirectory` |
| A `.shademodel` file | The saved model |
| An `.fbx` file | A `Folder` with one `MeshPart` per mesh, a `Model` named `LoadModel` with the whole file, and an `Animation` per clip |
| Any other file | A [FileAsset](FileAsset.md) |

Results are not archivable. Indexing an entry (`directory.Crate`) and `FindFirstChild` read the file on the calling thread; `LoadAsync` and `WaitForChild` read it in the background and only yield the calling coroutine.

## Properties

### AssetPath

The folder's path inside `assets/`, such as `models/props`.

## Methods

### LoadAsync

Loads the entry with this name on a background thread and returns the new instance, or `nil` if there is no such entry. Yields the calling coroutine. Raises an error if the file can't be loaded.

```lua
local props = game:GetService("FileStorage"):LoadAsync("props")
local crate = props:LoadAsync("Crate")
crate.Parent = workspace
```

### GetEntryNames

Returns the names of the entries directly inside this folder, without file extensions.

```lua
for _, name in props:GetEntryNames() do
	print(name)
end
```
