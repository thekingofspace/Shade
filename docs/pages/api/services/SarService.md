# SarService

SarService loads mods packed as SAR files (`.sar`) and holds the mods loaded in the current scene. It is hidden and exists on the client and on the server. See [Mods](../../mods.md) for making mods, building them with `shade-sar`, and keeping them across scenes.

Loaded mods are [SarFolder](../classes/SarFolder.md) children of SarService. SarService doesn't draw or simulate anything, so a mod's entry point moves or clones what should show into Workspace or GameUI. When the scene switches, the mods loaded in it are destroyed, unless [MemoryService](MemoryService.md#keepsar) keeps them.

Paths are absolute, or relative to the game folder: the project folder in Studio, and the folder holding the game's data in a compiled game. Mods usually live in `mods/`. In Studio, mods load only while playing.

## Methods

### LoadAsync

```lua
SarService:LoadAsync(path: string): SarFolder
```

Loads the SAR file at `path` into the current scene, starts its entry point and returns the mod's SarFolder. The calling script yields while the file's index and instance tree are read and its scripts are compiled, on worker threads. The entry point then runs until it first yields, before `LoadAsync` returns.

If the same SAR is already loaded in this scene, its SarFolder is returned and the entry point doesn't run again.

It raises an error when the file is missing, isn't a SAR, uses a newer SAR format than this build reads, has no entry point, or its entry point doesn't compile.

```lua
local SarService = game:GetService("SarService")

local mod = SarService:LoadAsync("mods/Lanterns.sar")
print(mod.Name, mod.Version, mod.Author)
```

### GetInfoAsync

```lua
SarService:GetInfoAsync(path: string): SarInfo
```

Reads a SAR's manifest without loading the mod. Only the start of the file is read. The table has:

| Field | Type | Meaning |
| --- | --- | --- |
| `Name` | string | The mod's name |
| `Version`, `Author`, `Description` | string | From the SarFolder, or from `sar.json` for `shade-sar` builds |
| `EntryPoint` | string | The entry script's path inside the mod, such as `Main` or `Scripts/Start` |
| `ShadeVersion` | string | The version of the program that wrote the file |
| `FormatVersion` | number | The SAR format version |
| `Scripts`, `Assets` | number | How many scripts and asset files the SAR holds |
| `File` | string | The full path of the file |

```lua
local SarService = game:GetService("SarService")
local info = SarService:GetInfoAsync("mods/Lanterns.sar")
print(`{info.Name} {info.Version} by {info.Author}`)
```

### ListAsync

```lua
SarService:ListAsync(folder: string?): { string }
```

Returns the paths of the `.sar` files directly inside `folder` (default `"mods"`), sorted by name, ready to pass to `LoadAsync`. A missing folder gives an empty list.

```lua
local SarService = game:GetService("SarService")
for _, path in SarService:ListAsync() do
	print(path)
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

Destroys a loaded mod now: its instances, and its scripts with their connections. It also releases it if `MemoryService:KeepSAR` kept it. Things the mod moved out of its SarFolder stay until the scene ends. It raises an error for anything that isn't a SarFolder loaded by `LoadAsync`.
