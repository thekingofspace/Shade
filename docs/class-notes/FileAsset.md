A file from the `assets/` folder that isn't a model, such as an image or a sound.

[FileStorage](FileStorage.md) and [FileDirectory](FileDirectory.md) return one when you look up such a file.

Its `Name` is the file name without its extension. It is not archivable, so it is never saved. To use the file in a property, pass its path to `AssetService:GetAsset`.

## Properties

### AssetPath

The file's path inside `assets/`, with `/` separators, such as `textures/brick.png`.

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
