# SarFolder

A [Folder](Folder.md) that is the root of a mod. Studio exports it as a SAR file that games load with [SarService](SarService.md). See [Mods](../../mods.md).

- **Inherits:** [BaseInstance](BaseInstance.md) › [Folder](Folder.md) › **SarFolder**
- **Creatable:** `Instance.new("SarFolder")`. Studio's Insert menu lists it under Modding.

Its name is the mod's name. Everything inside it goes into the SAR: instances, the source of every script, and the asset files its asset properties use. Right-click it in the Explorer and choose **Export as SAR…** to write the file.

When a game loads the SAR, a copy of the SarFolder is placed in SarService and its `EntryPoint` script starts. A loaded SarFolder isn't archivable, so it is never saved into a scene.

Also has everything from [Folder](Folder.md): the properties, methods and events of Folder and the classes above it work on SarFolder too. They are listed on those pages and not repeated here. SarFolder adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| EntryPoint | [Script](Script.md)`?` | `nil` | The Script that starts the mod. It must be inside the SarFolder and enabled, or the export fails. When the mod loads, this Script runs like any other Script in the game; the mod's other Scripts don't start by themselves. |
| Version | `string` | `""` | The mod's version, such as `1.2.0`. Copied into the SAR's manifest and shown by `SarService:GetInfoAsync`. |
| Author | `string` | `""` | Who made the mod. Copied into the SAR's manifest. |
| Description | `string` | `""` | A short description of the mod. Copied into the SAR's manifest. |

## Example

```lua
local sarFolder = Instance.new("SarFolder")
sarFolder.Parent = workspace
```
