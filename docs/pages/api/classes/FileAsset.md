# FileAsset

A file from the `assets/` folder that isn't a model, such as an image or a sound.

- **Inherits:** [BaseInstance](BaseInstance.md) › **FileAsset**
- **Not creatable:** the engine or Studio makes it. `Instance.new("FileAsset")` raises an error.

[FileStorage](FileStorage.md) and [FileDirectory](FileDirectory.md) return one when you look up such a file.

Its `Name` is the file name without its extension. It is not archivable, so it is never saved. To use the file in a property, pass its path to `AssetService:GetAsset`.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on FileAsset too. They are listed on those pages and not repeated here. FileAsset adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| AssetPath | `string` | `""` | The file's path inside `assets/`, with `/` separators, such as `textures/brick.png`. *Read only.* |

## Example

```lua
local storage = game:GetService("FileStorage")
local assets = game:GetService("AssetService")
local icon = storage:LoadAsync("icon")
if icon and icon:IsA("FileAsset") then
	local texture = Instance.new("Texture")
	texture.ColorMap = assets:GetAsset(icon.AssetPath)
	texture.Parent = workspace.Sign
end
```

## See also

- [Instances › FileAsset](../instance.md#fileasset)
