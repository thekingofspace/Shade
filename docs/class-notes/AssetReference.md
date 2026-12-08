Points at one asset file. It does nothing at runtime: scripts read its `Asset` to get the file, and exporting a [SarFolder](SarFolder.md) packs the file into the SAR. See [Mods](../../mods.md).

Use it for files a mod's scripts read themselves, such as JSON data or images they assign at runtime. Files that an instance already uses through an asset property (an ImageLabel's `Image`, a Sound's `SoundId`) are packed without one.

```lua
local AssetService = game:GetService("AssetService")
local HttpService = game:GetService("HttpService")

local config = HttpService:JSONDecode(AssetService:ReadAsync(script.Parent.Config.Asset.Path))
```

It works outside SarFolders too, as a named handle to a file.

## Properties

### Asset

The file, as an [AssetRef](../services/AssetService.md#assetref). Any kind of file is accepted. In Studio, press the field and click a file in the Assets panel; from Luau, assign `AssetService:GetAsset(path)`. Inside a loaded SAR the path starts with `.sar/<id>/`, the mod's place in the asset tree, and `AssetService` reads it from the SAR.
