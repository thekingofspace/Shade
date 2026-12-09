# Project files

A Shade project is a folder. This page lists the files Studio reads and writes, their formats, and how script files map to instances.

## Folder layout

```
MyGame/
  project.shade            project name, start scene, settings
  scenes/
    Main.shadescene        one file per scene
  shared.shadeshared       the Shared tree (GameModuleService)
  server.shadeserver       the Server tree (ServerScriptService)
  custom.shadecustom       the Custom tree (`service custom` services and their children)
  environment.shadeenv     encrypted environment values
  assets/                  textures, meshes, sounds, shaders, models
  classes/                 Shade Script: .class and .enum files, units, icons
  scripts/                 scripts without a DefaultPath, created on demand
    Main/                  client scripts of the Main scene
    Shared/                modules in GameModuleService
    Server/                server scripts
    Custom/                scripts inside `service custom` services
  plugins/                 Studio plugins
  extensions/              Rust extension crates
  mods/                    .sar mod archives the game loads (optional)
  sourcemap.json           written by Studio for luau-lsp
  fills.lsp                lsp-shade settings
  types.d.luau             generated Luau types
  .vscode/settings.json    luau-lsp settings for a new project
  .shade/                  keys, build crate, trash, local data
  build/                   compiled games
```

Studio creates `assets/`, `scenes/` and `extensions/` when it opens a project, if they are missing. `scripts/` and its subfolders only appear when a script without a `DefaultPath` gets its file, and Studio removes a script folder again once moving or deleting scripts leaves it empty. `server.shadeserver` appears on the first save. `custom.shadecustom` appears on the first save after a class says `service custom`; projects without such services never get one. `environment.shadeenv` appears when you add the first environment value. `plugins/` is only read if you create it; see [Studio plugins](plugins.md). `classes/` appears when you create the first class or enum; see [Shade Script](shade-script.md). `build/` appears after the first compile. `mods/` is only a convention: games load mods from it with [SarService](api/services/SarService.md), and nothing creates it; see [Mods](mods.md).

## project.shade

A JSON file:

```json
{
  "format": 2,
  "name": "MyGame",
  "start_scene": "Main",
  "settings": {
    "game_name": "MyGame",
    "author": "Ann",
    "version": "0.1.0",
    "icon": "icons/game.png",
    "show_splash": true,
    "compile": {
      "windows": false,
      "linux": true,
      "release": true,
      "include_server": true,
      "include_environment_key": false,
      "output_directory": "build"
    }
  }
}
```

| Field | Meaning |
| --- | --- |
| `format` | File format version. Studio refuses projects with a newer format. |
| `name` | Project name, shown in Studio. |
| `start_scene` | The scene a game loads first. Set it from the Assets panel. |
| `settings.game_name` | Name of the compiled executable. Empty means the project name. |
| `settings.author` | Who made the game. Set when the project is created. |
| `settings.version` | Version of the compiled game. |
| `settings.icon` | Image under `assets/` used as the game window's icon. Set it in Settings > Project > Icon. Empty means no icon. |
| `settings.show_splash` | Show the "Made with Shade" splash when a compiled game starts. Missing means on. See [Splash screen](building.md#splash-screen). |
| `settings.compile.*` | Compile settings. See [Building games](building.md). |

New projects compile for the platform Studio runs on.

## Scene, shared, server and custom files

`scenes/<Scene>.shadescene`, `shared.shadeshared`, `server.shadeserver` and `custom.shadecustom` all hold one instance tree:

```json
{
  "format": 2,
  "game": {
    "class": "DataModel",
    "uuid": "57a35652-9081-4a7a-8e26-8dbfc090c824",
    "name": "Game",
    "children": [
      {
        "class": "Workspace",
        "uuid": "6b91bff2-9236-46aa-94ae-a217fc00047f",
        "name": "Workspace",
        "properties": {
          "Gravity": { "type": "Number", "value": 196.2 }
        },
        "tags": ["Arena"],
        "attributes": {
          "Difficulty": { "type": "String", "value": "Hard" }
        },
        "children": []
      }
    ]
  }
}
```

Each instance has `class`, `uuid` and `name`. `properties`, `tags`, `attributes` and `children` are left out when empty. Every property the class marks as saved is written. Instances with `Archivable` off are not saved. Children of FileStorage are not saved in the scene; they go to their own model files (see [Models](#models)).

Values are tagged with their type:

| `type` | `value` |
| --- | --- |
| `Bool` | `true` or `false` |
| `Number` | a number |
| `String` | a string |
| `Vector3` | `[x, y, z]` |
| `CFrame` | `[x, y, z, R00, R01, R02, R10, R11, R12, R20, R21, R22]` |
| `Color3` | `[r, g, b]`, each 0 to 1 |
| `Vector2` | `[x, y]` |
| `UDim` | `[scale, offset]` |
| `UDim2` | `[xScale, xOffset, yScale, yOffset]` |
| `Rect` | `[minX, minY, maxX, maxY]` |
| `ColorSequence` | `[[time, r, g, b], ...]` |
| `NumberSequence` | `[[time, value, envelope], ...]` |
| `Enum` | the item name, for example `"Realistic"` |
| `Instance` | the UUID of the referenced instance, or `null` |
| `Uuid` | a UUID string |

When Studio loads a tree, it removes services that do not belong to that file and adds missing ones. A scene keeps scene services, the shared file keeps GameModuleService, and the server file keeps server services. See [Engine](engine.md#trees-and-scopes).

Scene names use letters, numbers, spaces, `-` and `_`, up to 64 characters.

### Models

`.shademodel` files in `assets/` hold one instance tree without the `format` wrapper. Studio writes them in two cases:

- **Export as Model** in the Explorer's right-click menu writes `assets/<Name>.shademodel`.
- `shade-sar` embeds `.shademodel` files from a mod folder; see [Mods](mods.md#folder-layout).
- Children of **FileStorage** are saved as `assets/<Name>.shademodel` on every save. Removing a child from FileStorage deletes its file on the next save.

A model gets fresh UUIDs each time it is loaded. Models cannot contain services.

## JSON and the binary format

Files you edit are JSON. Compiled builds store trees in a binary format instead: it starts with the magic bytes `SHDB`, is LZ4 compressed and is at version 4 (version 2 added attributes, 3 shader parameters and textures, 4 tags). The engine checks the magic bytes, so it reads either format from any tree file or model. Compile converts scenes, `shared.shadeshared`, `server.shadeserver` and `custom.shadecustom` to the binary format and puts them in the encrypted [game data](building.md#game-data).

### custom.shadecustom

The Custom tree: its root is a `DataModel` named `Custom`, and its children are the [`service custom`](shade-script.md#services-in-the-custom-panel) services with everything you put inside them in Studio's **Custom** panel. Loading creates a missing service for every `service custom` class, keeps child order and UUIDs, and keeps children that are no longer `service custom` services (with a warning in the Output) so nothing you made is lost. The whole tree is loaded into memory with the project; each game gets live copies of the services that reach it (clients, the server, or both). Compile packs it into the game data of each build that one of its services reaches, keeping only those services.

## environment.shadeenv

Environment values are secrets such as API keys. Edit them in **Settings > Environment**. The file is JSON, but every value is encrypted with ChaCha20-Poly1305:

```json
{
  "format": 1,
  "entries": {
    "API_KEY": { "scope": "Server", "nonce": "...", "ciphertext": "..." }
  }
}
```

- `scope` is `Client`, `Server` or `Both`. It decides which runtimes can read the value and which build it ships in.
- The key is 32 random bytes, stored as hex in `.shade/environment.key`. Studio creates it when you add the first value.
- The `SHADE_ENVIRONMENT_KEY` environment variable, if set to a valid hex key, is used instead of the file.
- Values are only decrypted when a script calls `EnvironmentService:GetAsync`.

## Assets

`assets/` is the root of the virtual file system. Asset properties store paths relative to it, such as `textures/rock.png`. The FileStorage service shows its contents to scripts. Studio rescans the folder every 2 seconds.

| Kind | Extensions |
| --- | --- |
| Images | `png`, `jpg`, `jpeg`, `webp`, `bmp`, `tga`, `gif`, `hdr`, `exr` |
| Meshes | `fbx` |
| Audio | `wav`, `ogg`, `mp3`, `flac` |
| Fonts | `ttf`, `otf`, `ttc` |
| Shaders | `shad` (graph), `shadcode` (code) |
| Custom shader nodes | `shadnode`, in `assets/shaders/nodes/` |
| Sound graphs | `shadsg` |
| Animations | `shadanim` |
| Models | `shademodel` |

## Scripts

Every Script and ModuleScript has a `SourcePath` property: the path of its file, relative to the project root, with `/` separators. Studio picks the path from the instance's place in the tree.

### Default layout

Without a `DefaultPath`, script files go under `scripts/`:

| Script is inside | Folder |
| --- | --- |
| GameScriptService | `scripts/<Scene>/` |
| Another scene service, such as Workspace | `scripts/<Scene>/<ServiceClass>/` |
| GameModuleService | `scripts/Shared/` |
| ServerScriptService | `scripts/Server/` |
| A `service custom` service | `scripts/Custom/<Service>/` |

- Each ancestor between the service and the script adds a folder with its name.
- A script's file is `<Name>.luau`, for both Script and ModuleScript.
- A script with scripts inside it becomes a folder: `<Name>/init.luau`, with its children next to `init.luau`.
- Characters other than letters, digits, `_`, `-` and spaces are replaced with `_`.
- When two scripts want the same path, the second gets a number: `Main2.luau`.

For this tree in the scene `Main`:

```
GameScriptService
  Main            (Script)
    Helper        (ModuleScript)
Workspace
  Door            (Part)
    Opener        (Script)
GameModuleService
  Utils           (Folder)
    Math          (ModuleScript)
ServerScriptService
  Boot            (Script)
```

the files are:

```
scripts/Main/Main/init.luau
scripts/Main/Main/Helper.luau
scripts/Main/Workspace/Door/Opener.luau
scripts/Shared/Utils/Math.luau
scripts/Server/Boot.luau
```

### When files move

- Inserting a script in Studio creates its file from a template.
- Renaming a script, or a folder that holds scripts, renames the files right away. Undo and redo rename them back.
- Other changes, such as moving a script to a new parent, move the files when you save.
- Deleting a script moves its file to `.shade/trash/<path>`. Undo moves it back.

### DefaultPath and SyncFolder

GameScriptService, ServerScriptService and GameModuleService have a `DefaultPath` property. A **SyncFolder** (a Folder with a `DefaultPath`, under Organization in the Insert menu) has one too. When `DefaultPath` is set, scripts inside that instance use this layout instead:

| Instance | File |
| --- | --- |
| Script | `<DefaultPath>/.../<Name>.script.luau` |
| ModuleScript | `<DefaultPath>/.../<Name>.luau` |
| Script with child scripts | `<DefaultPath>/.../<Name>/init.script.luau` |
| ModuleScript with child scripts | `<DefaultPath>/.../<Name>/init.luau` |
| ServerScript | `<DefaultPath>/.../<Name>.Server.luau` |
| SpawnableScript | `<DefaultPath>/.../<Name>.S.luau` |

The innermost SyncFolder or service with a `DefaultPath` wins. In the Properties panel, `DefaultPath` (and a script's `SourcePath`) apply when you press Enter, so files only move once you have typed the whole path. `DefaultPath` must be a folder inside the project: Studio turns `\` into `/`, trims slashes, and rejects `..`, `.`, `:` and absolute paths.

These folders sync both ways while you edit:

- Every 1.5 seconds Studio scans each `DefaultPath` folder for `.luau` files.
- A new `.script.luau` file becomes a Script, `.Server.luau` a ServerScript, `.S.luau` a SpawnableScript, `.b.luau` a BehaviourScript and any other `.luau` file a ModuleScript (the suffixes are case-sensitive, so `Name.server.luau` is a ModuleScript called `Name.server`). Subfolders become Folders. An `init` file names the script after its folder.
- When a file that Studio saw before disappears, its script is removed from the tree.
- A nested SyncFolder with its own `DefaultPath` is scanned on its own.
- Sync is off during Play.

Compile packs the `.luau` files of every `DefaultPath` folder into the builds that run those scripts: client folders into the game, ServerScriptService folders into the server, GameModuleService folders into both. `.Server.luau` and `.S.luau` files are never packed into the game build, wherever they are, and ServerScript and SpawnableScript instances are removed from the game build's scenes and shared tree.

## sourcemap.json and fills.lsp

Studio writes `sourcemap.json` in the Rojo format so [luau-lsp](lsp.md) can resolve `require` calls on instances.

- The root is a `DataModel` named after the project, with `project.shade` as its file.
- Its children are the open scene, the Shared tree, the Server tree and the Custom tree, merged by name and class.
- Each script node lists its `SourcePath` in `filePaths`.
- Studio checks once a second and rewrites the file only when it changed. The IPC action `sourcemap` forces a write.

When `fills.lsp` is missing, Studio creates it next to `sourcemap.json`. It never overwrites an existing one. It tells lsp-shade how the Shade tree works:

```json
{
  "tree": "sourcemap.json",
  "root": { "global": "game", "className": "DataModel" },
  "instanceClass": "BaseInstance",
  "serviceProvider": "DataModel",
  "serviceGetter": "GetService",
  "scriptGlobal": "script",
  "globals": ["workspace"],
  "moduleClasses": ["ModuleScript"],
  "serverScriptClasses": ["ServerScript", "SpawnableScript"],
  "clientScriptClasses": [],
  "runnableScriptClasses": ["Script"],
  "serverContainers": ["ServerScriptService"],
  "clientContainers": ["GameScriptService"],
  "commonServices": ["Workspace", "GameModuleService", "RunService", "UserInputService", "NetworkingService", "AssetService", "MemoryService"],
  "types": {}
}
```

`types.d.luau` holds the Luau types for every class. See [Generated types](types.md).

A new project also gets `.vscode/settings.json`, if there is none, that points luau-lsp at `types.d.luau`:

```json
{
  "luau-lsp.platform.type": "standard",
  "luau-lsp.types.definitionFiles": ["types.d.luau"],
  "luau-lsp.sourcemap.enabled": false
}
```

## The .shade folder

| Path | What it holds |
| --- | --- |
| `.shade/ipc.json` | Port and token of the running Studio. Removed when the project closes. See [Studio IPC](ipc.md). |
| `.shade/environment.key` | The environment key, as hex. |
| `.shade/pack.key` | The random key that encrypts the game data in builds when no encryption key is set. Created by the first compile that needs it. |
| `.shade/pack-key.txt` | The encryption key string from Settings > Compile, if you set one. See [Encryption key](building.md#encryption-key). |
| `.shade/pak-layout/` | `game.shadecache` and `server.shadecache`: where Compile put every file, so updates only change the paks that changed. Deleting them makes the next update replace every numbered pak. See [Layout cache](building.md#layout-cache). |
| `.shade/build/` | The Rust crate Compile generates. |
| `.shade/trash/` | Deleted scripts, and deleted assets under `trash/assets/<timestamp>/`. |
| `.shade/datastore/` | DataStoreService data while playing in Studio. |

## What is git-ignored

When Studio creates the environment key, it adds `.shade/` to the project's `.gitignore`, and creates that file if needed. Studio does not add anything else.

Other files are generated and can be ignored as well. For example:

```
.shade/
build/
sourcemap.json
types.d.luau
```

Keep the keys safe outside git. Without `.shade/environment.key` the environment values cannot be decrypted. Without `.shade/pack.key` (and no encryption key set) the next compile creates a new pack key, which changes all game data.
