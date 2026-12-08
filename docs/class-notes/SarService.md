SarService loads mods packed as SAR files and holds the mods loaded in the current scene. See [Mods](../../mods.md).

Loaded mods are children of SarService. SarService doesn't draw or simulate anything, so a mod's entry point moves or clones what should show into Workspace or GameUI. When the scene switches, the mods loaded in it are destroyed, unless they are kept with `MemoryService:KeepSAR`.

Paths are absolute, or relative to the game folder: the project folder in Studio, and the folder holding the game's data in a compiled game. In Studio, mods load only while playing.

## Methods

### LoadAsync

Loads the SAR file at `path` into the current scene, starts its entry point and returns the mod's [SarFolder](SarFolder.md). The calling script yields while the file is read and its scripts are compiled on worker threads. If the same SAR is already loaded in this scene, its SarFolder is returned and nothing runs again.

It raises an error when the file is missing, isn't a SAR, uses a newer SAR format, has no entry point, or its entry point doesn't compile.

```lua
local SarService = game:GetService("SarService")
local mod = SarService:LoadAsync("mods/Lanterns.sar")
print(mod.Name, mod.Version)
```

### GetInfoAsync

Reads a SAR's manifest without loading it: `Name`, `Version`, `Author`, `Description`, `EntryPoint` (the path of the entry script inside the mod), `ShadeVersion` (the version of the program that wrote it), `FormatVersion`, `Scripts` and `Assets` (counts) and `File` (the full path). Only the start of the file is read.

### ListAsync

Returns the paths of the `.sar` files in `folder` (default `"mods"`), sorted, ready to pass to `LoadAsync`. A missing folder gives an empty list.

```lua
local SarService = game:GetService("SarService")
for _, path in SarService:ListAsync() do
	local info = SarService:GetInfoAsync(path)
	print(info.Name, info.Version, info.Author)
end
```

### GetLoaded

Returns the SarFolders of the mods loaded in this scene.

### Unload

Destroys a loaded mod now: its instances, and its scripts with their connections. It also stops keeping it if `MemoryService:KeepSAR` kept it.
