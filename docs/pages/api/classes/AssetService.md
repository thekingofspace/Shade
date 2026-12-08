# AssetService

AssetService gives scripts access to files in the project's `assets/` folder.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **AssetService**
- **Service:** get it with `game:GetService("AssetService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Shared: game and server scripts. Each scene tree and the server tree has one.
- **Hidden:** Studio's Explorer doesn't show it.

`GetAsset` makes the references that asset properties take, such as `ImageLabel.Image` or `Sound.SoundId`. The other methods read and write raw asset data. It exists on the client and on the server.

Asset properties take an [AssetRef](../services/AssetService.md#assetref). Assigning a plain string raises an error.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on AssetService too. They are listed on those pages and not repeated here. AssetService adds no properties of its own.

## Methods

| Method | Description |
| --- | --- |
| [ReadAsync](#readasync)`(path: string): string` | *Yields.* Reads any file under `assets/` and returns its bytes as a string, without adding it to the asset store. |
| [LoadAsync](#loadasync)`(path: string): Asset` | *Yields.* Reads a file from `assets/` and returns it as an Asset. |
| [SaveAsync](#saveasync)`(asset: Asset, path: string): string` | *Yields.* Writes the asset's bytes to `path` inside `assets/`, creating folders as needed, and returns the saved path. |
| [Get](#get)`(id: string): Asset?` | *Overrides the method from [BaseInstance](BaseInstance.md).* Returns the asset with this id from the store, or `nil`. |
| [Create](#create)`(id: string, data: buffer \| string, kind: string?): Asset` | Makes an asset from a buffer or string and adds it to the store under `id`, replacing any asset with the same id. |
| [Remove](#remove)`(id: string): boolean` | Removes the asset with this id from the store. |
| [GetIds](#getids)`(): { string }` | Returns the ids of the assets in the store, sorted. |
| [GetAsset](#getasset)`(path: string): AssetRef` | Returns a reference to a file inside `assets/`. |
| [IsAsset](#isasset)`(path: string): boolean` | Returns `true` when the file at `path` (relative to `assets/`) can be read now, without yielding. |
| [GetPaks](#getpaks)`(): { { Name: string, Required: boolean, Installed: boolean } }` | Returns one table per pak of a compiled game: `Name` (the pak file name without `.shadepak`, such as `"0003"` or `"forest_dlc"`), `Required` and `Installed`. |
| [IsPakInstalled](#ispakinstalled)`(name: string): boolean` | Returns `true` when the compiled game has a pak with this name and its file is present. |

### ReadAsync

```lua
AssetService:ReadAsync(path: string): string
```

*Yields.*

Reads any file under `assets/` and returns its bytes as a string, without adding it to the asset store. The calling script yields while the file is read. It raises an error when the file is missing, is a folder, leaves `assets/`, or is in an optional pak that isn't installed (see [Pak groups and DLC](../../building.md#pak-groups-and-dlc)).

```lua
local AssetService = game:GetService("AssetService")
local HttpService = game:GetService("HttpService")

local items = HttpService:JSONDecode(AssetService:ReadAsync("data/items.json"))
```

### LoadAsync

```lua
AssetService:LoadAsync(path: string): Asset
```

*Yields.*

Reads a file from `assets/` and returns it as an Asset. The path can be a path inside `assets/` or a file name without its extension. If the store already holds an asset with that id, it is returned without reading the disk. The calling script yields while the file is read. It raises an error when the file is missing or is a folder.

```lua
local AssetService = game:GetService("AssetService")

local config = AssetService:LoadAsync("data/config.json")
print(config.Kind, config.Size)
print(config:ToString())
```

### SaveAsync

```lua
AssetService:SaveAsync(asset: Asset, path: string): string
```

*Yields.*

Writes the asset's bytes to `path` inside `assets/`, creating folders as needed, and returns the saved path. The path must stay inside `assets/`. The calling script yields while the file is written.

```lua
local AssetService = game:GetService("AssetService")

local notes = AssetService:Create("notes.txt", "first line\n")
local path = AssetService:SaveAsync(notes, "saved/notes.txt")
print("saved to", path)
```

### Get

```lua
AssetService:Get(id: string): Asset?
```

*Overrides the method from [BaseInstance](BaseInstance.md).*

Returns the asset with this id from the store, or `nil`. It never reads the disk.

```lua
local AssetService = game:GetService("AssetService")
local cached = AssetService:Get("data/config.json")
if cached then
	print("already loaded")
end
```

### Create

```lua
AssetService:Create(id: string, data: buffer | string, kind: string?): Asset
```

Makes an asset from a buffer or string and adds it to the store under `id`, replacing any asset with the same id. `kind` is one of `"Image"`, `"Audio"`, `"Model"`, `"Mesh"`, `"Text"` or `"Binary"` (any case). When it is omitted, the kind is guessed from the id's extension.

```lua
local AssetService = game:GetService("AssetService")

local bytes = buffer.create(4)
buffer.writeu32(bytes, 0, 12345)
local blob = AssetService:Create("session/blob", bytes, "Binary")
print(blob.Size)
```

### Remove

```lua
AssetService:Remove(id: string): boolean
```

Removes the asset with this id from the store. Returns true if there was one. The file on disk is not touched.

```lua
local AssetService = game:GetService("AssetService")
AssetService:Remove("session/blob")
```

### GetIds

```lua
AssetService:GetIds(): { string }
```

Returns the ids of the assets in the store, sorted.

```lua
local AssetService = game:GetService("AssetService")
for _, id in AssetService:GetIds() do
	print(id)
end
```

### GetAsset

```lua
AssetService:GetAsset(path: string): AssetRef
```

Returns a reference to a file inside `assets/`. The path uses `/` and is relative to the `assets/` folder. For a mesh inside an `.fbx` file, add `#` and the mesh name, as in `"models/Door.fbx#Handle"`. It raises an error when the file does not exist, when the path is a folder, or when the path leaves the `assets/` folder.

```lua
local AssetService = game:GetService("AssetService")

local sound = Instance.new("Sound")
sound.SoundId = AssetService:GetAsset("audio/click.ogg")
sound.Parent = game:GetService("SoundService")
```

### IsAsset

```lua
AssetService:IsAsset(path: string): boolean
```

Returns `true` when the file at `path` (relative to `assets/`) can be read now, without yielding. In a compiled game the file must be in the game data and its pak must be installed, so it is `false` for the assets of an optional pak (DLC) that the player doesn't have. In Studio and unpacked projects it checks the file under `assets/`, extension assets included. Folders and paths that leave `assets/` give `false`.

```lua
local AssetService = game:GetService("AssetService")

if AssetService:IsAsset("dlc/forest/forest.json") then
	print("The forest DLC is installed")
end
```

### GetPaks

```lua
AssetService:GetPaks(): { { Name: string, Required: boolean, Installed: boolean } }
```

Returns one table per pak of a compiled game: `Name` (the pak file name without `.shadepak`, such as `"0003"` or `"forest_dlc"`), `Required` and `Installed`. Numbered paks are always required. In Studio and unpacked projects there are no paks and the list is empty. See [Pak groups and DLC](../../building.md#pak-groups-and-dlc).

```lua
local AssetService = game:GetService("AssetService")

for _, pak in AssetService:GetPaks() do
	if not pak.Required then
		print(pak.Name, pak.Installed)
	end
end
```

### IsPakInstalled

```lua
AssetService:IsPakInstalled(name: string): boolean
```

Returns `true` when the compiled game has a pak with this name and its file is present. A pak installed while the game runs shows up within a second. In Studio and unpacked projects it returns `false`; use `IsAsset` for checks that should also pass there.

```lua
local AssetService = game:GetService("AssetService")
print(AssetService:IsPakInstalled("forest_dlc"))
```

## Events

| Event | Handler receives | Description |
| --- | --- | --- |
| [AssetAdded](#assetadded) | `asset: Asset` | Fires when an asset is added to the store: loaded from a file, made with `Create`, saved with `SaveAsync` or received over the network. |

### AssetAdded

```lua
AssetService.AssetAdded: GameBindableInput<Asset>
```

The handler receives `asset: Asset`.

Fires when an asset is added to the store: loaded from a file, made with `Create`, saved with `SaveAsync` or received over the network. See [signals](../signals.md).

```lua
local AssetService = game:GetService("AssetService")
AssetService.AssetAdded:BindAction("log", function(asset)
	print("asset added:", asset.Id, asset.Kind)
end)
```

## The asset store

`LoadAsync`, `Create` and `SaveAsync` put [Assets](../services/AssetService.md#asset) (raw bytes) into a store shared by every script in the process. An asset's id is its key in the store.

- Assets loaded from files are kept only while a script still holds them. Once nothing refers to one, it is dropped, and the next `LoadAsync` reads the file again.
- Assets made with `Create`, or received over the network, stay until you call `Remove`.

## Asset

Raw asset data held in the store.

| Name | Type | Description |
| --- | --- | --- |
| Id | string | The asset's id. For files, its path inside `assets/`. |
| Kind | string | `"Image"`, `"Audio"`, `"Model"`, `"Mesh"`, `"Text"` or `"Binary"`. |
| Size | number | Size of the data in bytes. |
| Source | string | Where it came from: `"File:<path>"`, `"Script"`, `"Network"` or `"External:<provider>"`. |

When the kind comes from an extension: `png`, `jpg`, `jpeg`, `webp`, `bmp`, `tga` and `gif` are `"Image"`; `wav`, `ogg`, `mp3` and `flac` are `"Audio"`; `shademodel` is `"Model"`; `glb`, `gltf`, `obj` and `fbx` are `"Mesh"`; `txt`, `json`, `luau`, `lua`, `csv` and `md` are `"Text"`; anything else is `"Binary"`.

#### ToBuffer

```lua
Asset:ToBuffer(): buffer
```

Returns a copy of the data as a buffer.

```lua
local AssetService = game:GetService("AssetService")
local image = AssetService:LoadAsync("ui/logo.png")
local bytes = image:ToBuffer()
print(buffer.readu8(bytes, 0))
```

#### ToString

```lua
Asset:ToString(): string
```

Returns the data as a string. This is the usual way to read text files.

```lua
local AssetService = game:GetService("AssetService")
local readme = AssetService:LoadAsync("docs/readme.txt")
print(readme:ToString())
```

## Example

```lua
local AssetService = game:GetService("AssetService")

local logo = Instance.new("ImageLabel")
logo.Image = AssetService:GetAsset("ui/logo.png")
```

## See also

- [AssetService guide](../services/AssetService.md)
