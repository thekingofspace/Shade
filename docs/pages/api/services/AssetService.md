# AssetService

AssetService gives scripts access to files in the project's `assets/` folder. `GetAsset` makes the references that asset properties take, such as `ImageLabel.Image` or `Sound.SoundId`. The other methods read and write raw asset data. It exists on the client and on the server.

Asset properties take an [AssetRef](#assetref). Assigning a plain string raises an error.

```lua
local AssetService = game:GetService("AssetService")

local logo = Instance.new("ImageLabel")
logo.Image = AssetService:GetAsset("ui/logo.png")
```

## The asset store

`LoadAsync`, `Create` and `SaveAsync` put [Assets](#asset) (raw bytes) into a store shared by every script in the process. An asset's id is its key in the store.

- Assets loaded from files are kept only while a script still holds them. Once nothing refers to one, it is dropped, and the next `LoadAsync` reads the file again.
- Assets made with `Create`, or received over the network, stay until you call `Remove`.

## Methods

### GetAsset

```lua
AssetService:GetAsset(path: string): AssetRef
```

Returns a reference to a file inside `assets/`. The path uses `/` and is relative to the `assets/` folder. For a mesh inside an `.fbx` file, add `#` and the mesh name, as in `"models/Door.fbx#Handle"`. For an animation clip inside one, add `#anim:` and the clip name, as in `"models/Robot.fbx#anim:Walk"` (see [FBX animations](../animation.md#fbx-animations)). It raises an error when the file does not exist, when the path is a folder, or when the path leaves the `assets/` folder.

```lua
local AssetService = game:GetService("AssetService")

local sound = Instance.new("Sound")
sound.SoundId = AssetService:GetAsset("audio/click.ogg")
sound.Parent = game:GetService("SoundService")
```

### ReadAsync

```lua
AssetService:ReadAsync(path: string): string
```

Reads any file in `assets/` and returns its contents as a string, exactly as stored. Use it for data in your own formats: JSON, CSV, plain text, level layouts, dialogue scripts, anything. The path is relative to `assets/` and uses `/`. The calling script yields while the file is read. Nothing is kept in the [asset store](#the-asset-store), so every call reads the file again; keep the result in a variable if you use it often.

It raises an error when the file does not exist, when the path is a folder, or when the path leaves the `assets/` folder. Files in `assets/` are packed into compiled builds, so `ReadAsync` works the same in Studio, in the player and on the server.

Add files by dropping them into `assets/`, or with **Import Files…**, **New Text File** or **New JSON File** in Studio's [Assets panel](../../studio.md#assets-panel).

```lua
local AssetService = game:GetService("AssetService")

local text = AssetService:ReadAsync("data/dialogue.txt")
for line in string.gmatch(text, "[^\n]+") do
	print(line)
end

local layout = AssetService:ReadAsync("levels/level1.map")
local rows = string.split(layout, "\n")
print(#rows, "rows")
```

To get the bytes as a `buffer`, or to share the data with other scripts through the asset store, use [LoadAsync](#loadasync) instead.

### LoadAsync

```lua
AssetService:LoadAsync(path: string): Asset
```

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

## Events

### AssetAdded

```lua
AssetService.AssetAdded: GameBindableInput<Asset>
```

Fires when an asset is added to the store: loaded from a file, made with `Create`, saved with `SaveAsync` or received over the network. See [signals](../signals.md).

```lua
local AssetService = game:GetService("AssetService")
AssetService.AssetAdded:BindAction("log", function(asset)
	print("asset added:", asset.Id, asset.Kind)
end)
```

## AssetRef

A reference to a file in `assets/`, returned by `GetAsset`. Assign it to asset properties. `tostring` returns its path, and two references to the same path are equal.

| Name | Type | Description |
| --- | --- | --- |
| Path | string | The path inside `assets/`, including any `#MeshName` part. |
| Name | string | The file name without its extension, or the mesh name for a `#MeshName` reference. |
| Kind | string | `"Image"`, `"Mesh"`, `"Shader"`, `"Video"` or `"Any"`, decided from the extension. Images are `png`, `jpg`, `jpeg`, `webp`, `bmp`, `tga`, `gif`, `hdr` and `exr`. Meshes are `fbx`. Shaders are `shad` and `shadcode`. Videos are `webm` and `mkv`. Everything else is `"Any"`. |

```lua
local AssetService = game:GetService("AssetService")
local handle = AssetService:GetAsset("models/Door.fbx#Handle")
print(handle.Path, handle.Name, handle.Kind)
```

## Asset

Raw asset data held in the store.

| Name | Type | Description |
| --- | --- | --- |
| Id | string | The asset's id. For files, its path inside `assets/`. |
| Kind | string | `"Image"`, `"Audio"`, `"Model"`, `"Mesh"`, `"Text"`, `"Video"` or `"Binary"`. |
| Size | number | Size of the data in bytes. |
| Source | string | Where it came from: `"File:<path>"`, `"Script"`, `"Network"` or `"External:<provider>"`. |

When the kind comes from an extension: `png`, `jpg`, `jpeg`, `webp`, `bmp`, `tga` and `gif` are `"Image"`; `wav`, `ogg`, `mp3` and `flac` are `"Audio"`; `shademodel` is `"Model"`; `glb`, `gltf`, `obj` and `fbx` are `"Mesh"`; `txt`, `json`, `luau`, `lua`, `csv` and `md` are `"Text"`; anything else is `"Binary"`.

### ToBuffer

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

### ToString

```lua
Asset:ToString(): string
```

Returns the data as a string. This is the usual way to read text files.

```lua
local AssetService = game:GetService("AssetService")
local readme = AssetService:LoadAsync("docs/readme.txt")
print(readme:ToString())
```
