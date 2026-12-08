# SarService

SarService loads mods packed as SAR files and holds the mods loaded in the current scene. See [Mods](../../mods.md).

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **SarService**
- **Service:** get it with `game:GetService("SarService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Shared: game and server scripts. Each scene tree and the server tree has one.
- **Hidden:** Studio's Explorer doesn't show it.

Loaded mods are children of SarService. SarService doesn't draw or simulate anything, so a mod's entry point moves or clones what should show into Workspace or GameUI. When the scene switches, the mods loaded in it are destroyed, unless they are kept with `MemoryService:KeepSAR`.

Paths are absolute, or relative to the game folder: the project folder in Studio, and the folder holding the game's data in a compiled game. In Studio, mods load only while playing.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on SarService too. They are listed on those pages and not repeated here. SarService adds no properties or events of its own.

## Methods

| Method | Description |
| --- | --- |
| [LoadAsync](#loadasync)`(path: string): SarFolder` | *Yields.* Loads the SAR file at `path` into the current scene, starts its entry point and returns the mod's [SarFolder](SarFolder.md). |
| [GetInfoAsync](#getinfoasync)`(path: string): SarInfo` | *Yields.* Reads a SAR's manifest without loading it: `Name`, `Version`, `Author`, `Description`, `EntryPoint` (the path of the entry script inside the mod), `ShadeVersion` (the version of the program that wrote it), `FormatVersion`, `Scripts` and `Assets` (counts) and `File` (the full path). |
| [ListAsync](#listasync)`(folder: string?): { string }` | *Yields.* Returns the paths of the `.sar` files in `folder` (default `"mods"`), sorted, ready to pass to `LoadAsync`. |
| [GetLoaded](#getloaded)`(): { SarFolder }` | Returns the SarFolders of the mods loaded in this scene. |
| [Unload](#unload)`(sar: SarFolder): ()` | Destroys a loaded mod now: its instances, and its scripts with their connections. |

### LoadAsync

```lua
SarService:LoadAsync(path: string): SarFolder
```

*Yields.*

Loads the SAR file at `path` into the current scene, starts its entry point and returns the mod's [SarFolder](SarFolder.md). The calling script yields while the file is read and its scripts are compiled on worker threads. If the same SAR is already loaded in this scene, its SarFolder is returned and nothing runs again.

It raises an error when the file is missing, isn't a SAR, uses a newer SAR format, has no entry point, or its entry point doesn't compile.

```lua
local SarService = game:GetService("SarService")
local mod = SarService:LoadAsync("mods/Lanterns.sar")
print(mod.Name, mod.Version)
```

### GetInfoAsync

```lua
SarService:GetInfoAsync(path: string): SarInfo
```

*Yields.*

Reads a SAR's manifest without loading it: `Name`, `Version`, `Author`, `Description`, `EntryPoint` (the path of the entry script inside the mod), `ShadeVersion` (the version of the program that wrote it), `FormatVersion`, `Scripts` and `Assets` (counts) and `File` (the full path). Only the start of the file is read.

### ListAsync

```lua
SarService:ListAsync(folder: string?): { string }
```

*Yields.*

Returns the paths of the `.sar` files in `folder` (default `"mods"`), sorted, ready to pass to `LoadAsync`. A missing folder gives an empty list.

```lua
local SarService = game:GetService("SarService")
for _, path in SarService:ListAsync() do
	local info = SarService:GetInfoAsync(path)
	print(info.Name, info.Version, info.Author)
end
```

### GetLoaded

```lua
SarService:GetLoaded(): { SarFolder }
```

Returns the SarFolders of the mods loaded in this scene.

### Unload

```lua
SarService:Unload(sar: SarFolder): ()
```

Destroys a loaded mod now: its instances, and its scripts with their connections. It also stops keeping it if `MemoryService:KeepSAR` kept it.

## Example

```lua
local sarService = game:GetService("SarService")
```

## See also

- [SarService guide](../services/SarService.md)
