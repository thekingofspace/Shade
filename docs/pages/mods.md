# Mods (SAR files)

A SAR (Shade archive, `.sar`) is a mod packed into one file: a folder of instances, the source of its scripts and the asset files they use. A game loads SAR files while it runs, from a path on disk, and the mod's entry script runs like any other Script in the game.

Use SARs for player-made mods, content packs and levels that ship separately from the game.

- Make a mod in Studio with a [SarFolder](api/classes/SarFolder.md) and export it, or build one from a plain folder with the [`shade-sar`](#building-mods-without-studio) tool.
- Load it from a game with [SarService](api/services/SarService.md): `SarService:LoadAsync("mods/MyMod.sar")`.
- A loaded mod belongs to the current scene. [`MemoryService:KeepSAR`](#keeping-a-mod-across-scenes) keeps it for every later scene.

A mod runs with the same access as the game's own scripts. Read [Security](#security) before you add mod loading to a game.

## Making a mod in Studio

1. Insert a **SarFolder** (Insert menu, **Modding**). Its name is the mod's name. Fill in `Version`, `Author` and `Description` in the Properties panel.
2. Put the mod inside it: Scripts, ModuleScripts, Folders, models, GUIs, sounds.
3. Add a Script that starts the mod and set the SarFolder's **EntryPoint** to it. The entry point is the only script that runs by itself when the mod loads. Other Scripts in the folder don't start, so put the rest of the mod's code in ModuleScripts and `require` them from the entry point.
4. For data files the mod reads (JSON, text, images for its own use), add an **AssetReference** (Insert menu, **Modding**) and set its `Asset` the usual way: press the field, then click the file in the Assets panel.

An AssetReference does nothing at runtime. It marks a file as part of the mod, so the export packs it, and it gives scripts a handle to the file:

```lua
local AssetService = game:GetService("AssetService")
local HttpService = game:GetService("HttpService")

local config = HttpService:JSONDecode(AssetService:ReadAsync(script.Parent.Config.Asset.Path))
```

### Exporting

Right-click the SarFolder in the Explorer and choose **Export as SAR…**. Studio suggests `mods/<Name>.sar` when the project has a `mods/` folder. The file is written in the background, and the Output gets an `Exported <Name> as a SAR: ...` line with the counts and size, or `Export failed: ...`.

The SAR gets:

- the SarFolder and everything inside it, with all properties, attributes and tags;
- the source of every script in it;
- every asset file used by an asset property anywhere in the folder: `AssetReference.Asset`, `ImageLabel.Image`, `MeshPart.MeshId`, `Sound.SoundId`, materials, shader textures and so on;
- the files those assets refer to (a shader graph's textures, a glTF's buffers, an OBJ's materials), and files named in quotes in the mod's scripts, such as `AssetService:GetAsset("sounds/open.ogg")`. These follow the same rules as [Shade model export](models.md#shade-models-ssmf).

Export stops with an error when:

- `EntryPoint` is empty, points outside the SarFolder, or points at a disabled Script;
- the entry point's source file can't be read.

It warns, in the report window, about:

- properties that point at instances outside the SarFolder (such as a Weld's `Part0`): they are empty when the mod loads;
- asset files that were referenced but not found: they aren't in the SAR, so those properties look for the file in the game that loads the mod.

Tools can export through [Studio IPC](ipc.md#export-sar): `shade_studio ipc MyGame export_sar '{"path": "Workspace.Lanterns", "file": "/tmp/Lanterns.sar"}'`.

## Building mods without Studio

`shade-sar` builds a SAR from an ordinary folder. It is a small program that doesn't need the engine, Studio or Luau, so modders can make mods with any editor.

### Installing shade-sar

The Shade installer can install it for you: tick **Also install shade-sar (mod builder for the command line)**, or untick Shade Studio to install shade-sar alone. From a terminal, run `shade_installer --install --components sar` (or `shade_installer --install-sar` next to an existing Studio), or the install script with `SHADE_INSTALL_SAR=1` (add `SHADE_INSTALL_STUDIO=0` for shade-sar only). On Linux it goes to `~/.local/share/shade/bin/shade-sar` with a `shade-sar` link in `~/.local/bin`; on Windows to `%LOCALAPPDATA%\Shade\cli\shade-sar.exe`, and that folder is added to your user PATH. Open a new terminal, then run `shade-sar`. Updating Shade updates shade-sar to the same release; `shade_installer --update sar` updates a shade-sar installed on its own, and `shade_installer --remove sar` removes it. See [shade-sar](getting-started.md#shade-sar).

Other ways to get it:

- Download `shade-sar-linux-x64` or `shade-sar-windows-x64.exe` from the [latest release](https://github.com/thekingofspace/Shade/releases/latest).
- Or build it with Rust 1.85 or newer: `cargo install --locked --git https://github.com/thekingofspace/Shade shade_sar` installs the `shade-sar` command into `~/.cargo/bin`. Add `--tag v<version>` to match a Shade release. It only builds `shade_sar` and its four small dependencies (serde, serde_json, lz4_flex, crc32fast), not the engine.
- Or, from a clone of the repository: `cargo build --release -p shade_sar`, then use `target/release/shade-sar`.

### Commands

| Command | What it does |
| --- | --- |
| `shade-sar new <name> [--dir <parent>]` | Makes a mod folder with `sar.json`, `Main.script.luau`, `lib/Greeting.luau` and an empty `assets/` |
| `shade-sar build <folder> [-o <file.sar>]` | Checks the folder and writes the SAR. Without `-o` it writes `<name>.sar` next to the folder |
| `shade-sar check <folder>` | Checks the folder without writing anything |
| `shade-sar info <file.sar>` | Prints the manifest: name, version, author, description, entry point, writer, counts |
| `shade-sar list <file.sar>` | Lists every file in the archive with its size and stored size |
| `shade-sar extract <file.sar> <folder>` | Unpacks `manifest.json`, `tree.shademodel`, `scripts/` and `assets/` for inspection |

Problems are printed as `path:line: message` where a line is known, and the exit code is 1. Nothing is written when there is an error.

### Folder layout

```
Lanterns/
├── sar.json                 the manifest
├── Main.script.luau         a Script named Main (the entry point)
├── lib/                     a Folder named lib
│   ├── Lanterns.luau        a ModuleScript named Lanterns
│   └── Shop/
│       ├── init.luau        the folder becomes a ModuleScript named Shop
│       └── Prices.luau      a ModuleScript inside Shop
├── Models/
│   └── Stand.shademodel     a model saved from Studio, embedded as Stand
└── assets/                  data files: every file here is packed
    ├── data/lanterns.json
    └── ui/lantern.png
```

The folder itself becomes the SarFolder. Inside it, files and folders map to instances with Shade's script naming:

| File | Instance |
| --- | --- |
| `Name.script.luau` | Script |
| `Name.luau` | ModuleScript |
| `Name/init.script.luau`, `Name/init.luau` | The folder becomes that Script or ModuleScript, and its other files are its children |
| a folder | Folder |
| `Name.shademodel` | The model inside it (JSON, as Studio saves FileStorage models), renamed to `Name` |
| `assets/**` | Not instances: every file is packed, at its path inside `assets/` |

Rules:

- Names must be unique among siblings: `Tool.luau` next to a `Tool/` folder is an error.
- Other files are errors, so a stray file never goes missing silently. Data files belong in `assets/`.
- Files and folders whose names start with `.` are skipped. At the top level, `README`, `LICENSE` and `CHANGELOG` files (any extension) and `.sar` files are skipped too.
- `ServerScript`, `SpawnableScript` and `BehaviourScript` files (`.Server.luau`, `.S.luau`, `.b.luau`) can't be built by `shade-sar`; export those mods from Studio.
- A model's scripts keep their `SourcePath`. If that path exists in the mod folder, the source is packed; otherwise `shade-sar` warns that the script won't run. Asset files a model uses must be in `assets/` at the same paths they have in the project.
- Scripts are packed as source. The game compiles them when it loads the mod.

### sar.json

```json
{
  "name": "Lanterns",
  "version": "1.0.0",
  "author": "Shade",
  "description": "Places glowing lanterns.",
  "entry": "Main.script.luau",
  "references": {
    "Assets/Config": "data/lanterns.json",
    "Assets/Icon": "ui/lantern.png"
  }
}
```

| Field | Meaning |
| --- | --- |
| `name` | The mod's name, used for the SarFolder. Required |
| `version`, `author`, `description` | Copied to the SarFolder's properties and the manifest |
| `entry` | The entry script: a `.script.luau` file, or a folder with an `init.script.luau`. Required |
| `references` | AssetReferences to create. Each key is an instance path inside the mod (missing Folders are created), each value a file in `assets/` |

Unknown fields are errors, which catches typos.

### Worked example

The repository's `docs/examples/sar-mod` folder is the Lanterns mod above. `Main.script.luau`:

```lua
local AssetService = game:GetService("AssetService")
local HttpService = game:GetService("HttpService")
local Lanterns = require(script.Parent.lib.Lanterns)

local mod = script.Parent
local config = HttpService:JSONDecode(AssetService:ReadAsync(mod.Assets.Config.Asset.Path))
local placed = Lanterns.place(config)

local api = game:GetService("GameModuleService"):FindFirstChild("ModApi")
if api then
	require(api).register(mod.Name, placed)
end

print(`{mod.Name} {mod.Version} placed {#placed} lantern(s)`)
```

Build it into a game's `mods/` folder and check the result:

```bash
shade-sar build docs/examples/sar-mod -o MyGame/mods/Lanterns.sar
shade-sar info MyGame/mods/Lanterns.sar
```

## Loading a mod

```lua
local SarService = game:GetService("SarService")

for _, path in SarService:ListAsync() do
	local info = SarService:GetInfoAsync(path)
	print(info.Name, info.Version, info.Author, info.Description)
end

local lanterns = SarService:LoadAsync("mods/Lanterns.sar")
print(lanterns.Name, lanterns.Version)
```

Paths are absolute, or relative to the game folder: the project folder in Studio, and the folder that holds the game's data in a compiled game. `mods/` is the usual place, and `ListAsync` lists the `.sar` files in it by default.

`LoadAsync` yields the calling script while the file's index and instance tree are read and its scripts are compiled, all on worker threads. Then it:

1. places the mod's SarFolder in [SarService](api/services/SarService.md), in the current scene;
2. starts the entry point, which runs until it first yields;
3. returns the SarFolder.

Loading a SAR that is already loaded in the scene returns the same SarFolder and doesn't run the entry point again. `SarService:GetLoaded()` lists the loaded mods, and `SarService:Unload(mod)` removes one.

In Studio, mods load only while playing. `LoadAsync` raises an error with a clear message when the file is missing, isn't a SAR, was made with a newer SAR format, or when its entry point is missing or doesn't compile.

## What a mod's scripts can do

A mod's scripts run in the game's runtime, like the game's own scripts:

- `game`, `workspace` and every service, including [SceneService](api/services/SceneService.md);
- `require` on the mod's own ModuleScripts (`require(script.Parent.lib.Lanterns)`) and on the game's GameModuleService modules (`require(game:GetService("GameModuleService").ModApi)`);
- signals, `task`, data stores, connections and everything else.

SarService doesn't draw anything. A mod that adds parts or GUI moves or clones them where they show:

```lua
local mod = script.Parent
mod.Map:Clone().Parent = workspace
mod.Hud.Parent = game:GetService("GameUI")
```

A good way to let mods hook into a game is a ModuleScript in GameModuleService that the game owns, such as `ModApi` in the example, with functions for the things mods may change.

### Assets in a mod

Inside a loaded mod, asset properties point at the mod's own files. An AssetReference's `Asset` is an [AssetRef](api/services/AssetService.md#assetref) whose path starts with `.sar/<id>/`, the mod's place in the asset tree:

```lua
local AssetService = game:GetService("AssetService")
local icon = script.Parent.Assets.Icon.Asset
local image = Instance.new("ImageLabel")
image.Image = icon
local bytes = AssetService:ReadAsync(icon.Path)
```

`AssetService:GetAsset`, `ReadAsync` and `LoadAsync` take these paths. Called from the mod's own scripts with a plain path, such as `AssetService:GetAsset("ui/lantern.png")`, they look in the mod first and then in the game. Text assets that name other files in the mod by their plain path, such as a shader graph's textures, are pointed at the mod's copies when they are read.

Files are read from the SAR only when something uses them, and they are not kept in memory beyond the engine's usual caches.

## Scenes and keeping mods

A loaded mod belongs to the scene it was loaded in. When the scene switches, its SarFolder is destroyed, its scripts stop and their connections are released, and the SAR is closed once nothing else uses it. Anything the mod put in Workspace or GameUI goes away with the scene as well.

### Keeping a mod across scenes

`MemoryService:KeepSAR(mod)` keeps a loaded mod for every later scene:

```lua
local MemoryService = game:GetService("MemoryService")
local SarService = game:GetService("SarService")

local lanterns = SarService:LoadAsync("mods/Lanterns.sar")
MemoryService:KeepSAR(lanterns)
```

What is kept is the archive: its index, its place in the asset tree and its compiled scripts. When the next scene starts, the engine places a fresh copy of the mod's SarFolder from the SAR in that scene's SarService, and its entry point runs again, after the scene's own scripts have started. So a kept mod behaves the same in every scene.

What is not kept: changes to the mod's instances, the values in its scripts' variables, and anything it created in the old scene. Keep state in MemoryService tables, which survive scene switches:

```lua
local MemoryService = game:GetService("MemoryService")
local state = MemoryService:GetTable("LanternsMod")
state.Visits = (state.Visits or 0) + 1
```

A loader script that loads every mod in each scene is safe: `LoadAsync` returns the kept copy instead of loading the mod twice.

| Method | Does |
| --- | --- |
| `MemoryService:KeepSAR(mod)` | Keeps the mod for later scenes. Keeping it twice is the same as once |
| `MemoryService:ReleaseSAR(mod)` | Stops keeping it, returning whether it was kept. It stays loaded until the scene ends |
| `MemoryService:IsSARKept(mod)` | Whether the mod is kept |
| `MemoryService:GetKeptSARs()` | The kept mods loaded in this scene |
| `SarService:Unload(mod)` | Releases the mod and destroys it now |

Kept mods last until the game closes. In Studio, stopping Play releases them all. The server tree never switches scenes, so mods loaded on the server last until they are unloaded or the server stops, and `KeepSAR` raises an error there.

## Security

A mod's scripts can do anything the game's scripts can: change the game, read and write data stores, open connections, make HTTP requests when HttpService allows them. A SAR is not a sandbox, and SAR files are not encrypted or signed.

- Load only mods the player chose: for example files the player put in the game's `mods/` folder, listed in a mods menu the player turns on.
- Never download SARs and load them automatically, and never load SARs sent by other players.
- Show `GetInfoAsync` details (name, author, version) before loading, so players know what they are turning on.

## The SAR format

Programs other than Shade can read and write SARs. The format lives in the `shade_sar` crate, which both Shade and `shade-sar` use.

| Part | Contents |
| --- | --- |
| Header, 16 bytes | Magic `SSAR`, format version (u16, little-endian, currently 1), flags (u16, 0), index length (u32), CRC32 of the stored index (u32) |
| Index | LZ4 block with its size prepended, holding JSON: `manifest`, `tree`, `scripts` and `assets` |
| Data | Every file once, one after another |

The manifest has `name`, `version`, `author`, `description`, `entry_point` (instance names from the SarFolder down to the entry script), `shade_version`, `writer` (`Shade Studio` or `shade-sar`) and `format_version`. Each file entry has `offset` (from the end of the index), `stored` and `size` in bytes, the `crc32` of the file, and `lz4` when the file is stored as an LZ4 block (only when that makes it smaller).

- `tree` is the instance tree in the JSON `.shademodel` schema, with a SarFolder at the root.
- `scripts` maps each script's `SourcePath` to its source.
- `assets` maps paths inside `assets/` to the files.

Opening a SAR reads only the header and the index. Each file is read and checked against its CRC32 when it is first needed.

Readers refuse a format version newer than they know. The engine identifies a loaded SAR by a hash of its index, so the same file loaded twice is mounted once.
