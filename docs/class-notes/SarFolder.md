A [Folder](Folder.md) that is the root of a mod. Studio exports it as a SAR file that games load with [SarService](SarService.md). See [Mods](../../mods.md).

Its name is the mod's name. Everything inside it goes into the SAR: instances, the source of every script, and the asset files its asset properties use. Right-click it in the Explorer and choose **Export as SAR…** to write the file.

When a game loads the SAR, a copy of the SarFolder is placed in SarService and its `EntryPoint` script starts. A loaded SarFolder isn't archivable, so it is never saved into a scene.

## Properties

### EntryPoint

The Script that starts the mod. It must be inside the SarFolder and enabled, or the export fails. When the mod loads, this Script runs like any other Script in the game; the mod's other Scripts don't start by themselves.

### Version

The mod's version, such as `1.2.0`. Copied into the SAR's manifest and shown by `SarService:GetInfoAsync`.

### Author

Who made the mod. Copied into the SAR's manifest.

### Description

A short description of the mod. Copied into the SAR's manifest.
