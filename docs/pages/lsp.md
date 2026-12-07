# Luau LSP

Shade ships its own build of [luau-lsp](https://github.com/JohnnyMorganz/luau-lsp), the Luau language server. It adds a custom platform that reads a `fills.lsp` file in your project. With it, the server knows Shade's instance tree and resolves `require` calls through instances. The VS Code extension for this build is called **Luau Language Server (Shade)** (`shade.luau-lsp-shade`).

## What you get

- Autocomplete and hover for Shade's API: classes, properties, methods, enums, datatypes and services. These come from `types.d.luau`, which Studio generates (see [Types](types.md)).
- Type checking as you type.
- A typed instance tree. `game:GetService("Workspace").Level.Ball`, `script.Parent`, and `FindFirstChild` or `WaitForChild` with a literal name all resolve to the real instances in your scene.
- Children that don't exist are reported as errors.
- Typed requires. `require(game:GetService("GameModuleService").Greeter)` resolves to the module file and the type it returns.
- Service names are completed inside `GetService("...")`. The server also auto-imports services and module requires.
- Color swatches and a color picker on `Color3.new`, `Color3.fromRGB`, `Color3.fromHSV`, `Color3.fromHex` and any function marked with `--![TakeColor]` (see [Color pickers](#color-pickers)).
- The usual luau-lsp features, such as signature help and go to definition.

## Install the extension

You need VS Code 1.82 or newer.

### Option A: prebuilt extension

Each Shade release includes `luau-lsp-shade-<version>.vsix`. It bundles the server for Linux x64 and Windows x64. Download it, then run:

```bash
code --install-extension luau-lsp-shade-<version>.vsix
```

You can also install it from VS Code: open the Extensions view, open the `...` menu and choose **Install from VSIX...**.

To update the extension, install the `.vsix` from a newer release.

### Option B: build it yourself

You need CMake 3.19 or newer, a C++17 compiler, Node.js with npm, and the Shade source. Each command block below starts from the Shade repository root.

#### Build the server

The Luau sources live in `lsp-shade/luau`. If that folder is empty in your checkout (it is a git submodule there), fetch it first with `git submodule update --init --recursive` inside `lsp-shade`.

```bash
cd lsp-shade
cmake -S . -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build --target Luau.LanguageServer.CLI --config Release -j 8
```

The build target is `Luau.LanguageServer.CLI`, and the binary it produces is named `luau-lsp`. On Linux it is `build/luau-lsp`. On Windows it is `luau-lsp.exe`. Multi-config generators such as Visual Studio put it in `build/Release/`.

To build the Windows server from Linux with MinGW, do what the release build does:

```bash
cd lsp-shade
cmake -S . -B build-windows -G Ninja -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_SYSTEM_NAME=Windows \
    -DCMAKE_C_COMPILER=x86_64-w64-mingw32-gcc \
    -DCMAKE_CXX_COMPILER=x86_64-w64-mingw32-g++ \
    -DCMAKE_EXE_LINKER_FLAGS="-static -static-libgcc -static-libstdc++"
cmake --build build-windows --target Luau.LanguageServer.CLI -j 8
```

#### Build the VS Code extension

The extension runs the server binary in its own `bin` folder: `bin/server` on Linux and `bin/server.exe` on Windows. Copy the server there, then package:

```bash
cd lsp-shade/editors/code
npm ci
mkdir -p bin
cp ../../build/luau-lsp bin/server
npx @vscode/vsce package -o luau-lsp-shade.vsix
```

For Windows, copy `luau-lsp.exe` to `bin/server.exe` instead. To make one `.vsix` that works on both systems, put both files in `bin/`.

`vsce package` runs the extension's `vscode:prepublish` script. That script type-checks the extension and bundles it into `dist/`.

#### Install it

```bash
code --install-extension lsp-shade/editors/code/luau-lsp-shade.vsix
```

### Use a server binary from elsewhere

The `luau-lsp.server.path` setting makes the extension run a different server binary, such as your own debug build or the `luau-lsp` program from a Shade release archive.

```json
{
  "luau-lsp.server.path": "~/tools/luau-lsp"
}
```

- The path can be absolute, start with `~/`, or be relative to the first workspace folder.
- If the file does not exist, the extension shows a warning and falls back to the bundled binary.
- Changing the setting prompts you to reload the server.
- The binary must be the Shade build. The upstream server does not read `fills.lsp`.

The upstream extension can also run the Shade server through this setting. In that case, also set `"luau-lsp.platform.type": "standard"` and `"luau-lsp.sourcemap.autogenerate": false`, so that it does not download Roblox definitions or run Rojo.

## Open a project

Open the project folder itself (`MyGame/`) in VS Code, not a parent folder. The server and the extension only look for `fills.lsp` at the root of a workspace folder.

Open the project in Studio at least once. That creates `types.d.luau`, `sourcemap.json` and `fills.lsp`. Keep Studio open while you edit scripts, so the sourcemap follows your changes.

## Files Studio writes

| File | When | Edit it? |
| --- | --- | --- |
| `types.d.luau` | Each time Studio opens the project. The player and the server also write it when they run a project folder (not a compiled build). The file is only rewritten when its content changes. | No. Your changes are overwritten. |
| `sourcemap.json` | Studio checks once per second while the project is open, and rewrites the file only when the tree has changed. | No. Studio overwrites it. |
| `fills.lsp` | When Studio writes the sourcemap, but only if `fills.lsp` is missing. | Yes. Studio never overwrites it. |
| `.vscode/settings.json` | When Studio creates a new project, but only if the file is missing. | Yes. |

`sourcemap.json` uses the Rojo sourcemap format and is written on one line. It holds the scene that is open in Studio, the shared tree (`GameModuleService`) and the server tree (`ServerScriptService`). The root node has the project's name and class `DataModel`. Scripts list their file. Laid out for reading, it looks like this:

```json
{
  "name": "MyGame",
  "className": "DataModel",
  "filePaths": ["project.shade"],
  "children": [
    { "name": "Workspace", "className": "Workspace" },
    {
      "name": "GameScriptService",
      "className": "GameScriptService",
      "children": [
        { "name": "Main", "className": "Script", "filePaths": ["scripts/Main/Main.luau"] }
      ]
    },
    {
      "name": "GameModuleService",
      "className": "GameModuleService",
      "children": [
        { "name": "Greeter", "className": "ModuleScript", "filePaths": ["scripts/Shared/Greeter.luau"] }
      ]
    }
  ]
}
```

Two commands write these files on demand:

```bash
shade_studio --write-types MyGame
shade_studio ipc MyGame sourcemap '{}'
```

The first command writes `MyGame/types.d.luau` and exits. The second makes a running Studio, with `MyGame` open, rewrite `sourcemap.json` now. It also creates `fills.lsp` if that file is missing.

If you delete `fills.lsp`, Studio writes the default again the next time it writes the sourcemap. That happens on the next tree change, the next time Studio opens the project, or when you run the `sourcemap` IPC action.

See [Project files](project-files.md) for the rest of the project layout.

## fills.lsp

`fills.lsp` is a JSON object, and comments are allowed. Its fields replace the names that the Roblox platform hardcodes. Any field you leave out falls back to Roblox's name. A list field accepts either one string or a list of strings.

This is the file Studio writes:

```json
{
  "clientContainers": ["GameScriptService"],
  "clientScriptClasses": [],
  "commonServices": [
    "Workspace",
    "GameModuleService",
    "RunService",
    "UserInputService",
    "NetworkingService",
    "AssetService",
    "MemoryService"
  ],
  "globals": ["workspace"],
  "instanceClass": "BaseInstance",
  "moduleClasses": ["ModuleScript"],
  "root": { "className": "DataModel", "global": "game" },
  "runnableScriptClasses": ["Script"],
  "scriptGlobal": "script",
  "serverContainers": ["ServerScriptService"],
  "serverScriptClasses": ["ServerScript", "SpawnableScript"],
  "serviceGetter": "GetService",
  "serviceProvider": "DataModel",
  "tree": "sourcemap.json",
  "types": {}
}
```

| Field | Meaning | Shade value |
| --- | --- | --- |
| `tree` | The tree file, relative to the project root. | `sourcemap.json`. If left out: `luau-lsp.sourcemap.sourcemapFile`. |
| `root` | The root global. Either a string (the global's name) or `{ "global", "className" }`. | `game`, class `DataModel` |
| `instanceClass` | The base class every tree node extends. | `BaseInstance` |
| `serviceProvider` | The class that has the service getter. | `DataModel` |
| `serviceGetter` | The method that returns a service. | `GetService` |
| `scriptGlobal` | The global bound to the current script's node. | `script` |
| `globals` | Extra globals that point into the tree. | `["workspace"]` |
| `parentProperty` | The parent property. | Not written. Falls back to `Parent`. |
| `findChild` | The child lookup method. | Not written. Falls back to `FindFirstChild`. |
| `waitForChild` | The child wait method. | Not written. Falls back to `WaitForChild`. |
| `findAncestor` | The ancestor lookup method. | Not written. Falls back to `FindFirstAncestor`. |
| `moduleClasses` | Classes that `require` treats as modules. | `["ModuleScript"]` |
| `runnableScriptClasses` | Classes checked as scripts rather than modules. | `["Script"]` |
| `serverScriptClasses` | Classes that always run on the server. | `["ServerScript", "SpawnableScript"]` |
| `clientScriptClasses` | Classes that always run on the client. | `[]` |
| `serverContainers` | Containers whose descendants run on the server. | `["ServerScriptService"]` |
| `clientContainers` | Containers whose descendants run on the client. | `["GameScriptService"]` |
| `services` | Service names offered in `GetService("...")` completion and service auto-imports. | Not written. Falls back to the children of the tree root. |
| `commonServices` | Services listed first when completing `GetService("...")`. | See the file above. |
| `types` | Type overrides by path: `"Path.To.Node": "TypeName"`. | `{}` |

Script classes are left empty because in Shade a `Script` runs wherever its container is. The container decides the side. Auto-import uses this, so a client script is not offered modules from `ServerScriptService`, and a server script is not offered client modules. Modules in other places, such as `GameModuleService`, are shared and offered to both.

### Typing tree nodes

`types` gives a tree node a type from a definitions file:

```json
{
  "types": {
    "Workspace.Level.Hero": "Character"
  }
}
```

- Paths are dot-separated from the root. A leading `game` or the project name is optional, so `Workspace.Level.Hero` and `game.Workspace.Level.Hero` mean the same node.
- If the type is a class (`declare extern type`), the node becomes a subclass of it. It keeps the class's members and gains its own children.
- Any other type, such as a table type, is used as it is.
- If no node exists at a path, the server logs a warning in the output channel.

Studio regenerates `types.d.luau`, so put your own types in a separate definitions file. Then add that file to `luau-lsp.types.definitionFiles` (see below).

The tree file format also allows a `type` field on each node. Studio rewrites `sourcemap.json` and does not write that field, so use `types` in `fills.lsp` instead.

### Reloading

The server watches `fills.lsp` and the tree file. When Studio rewrites `sourcemap.json`, the tree types update on their own.

When you edit `fills.lsp`, the server reloads it. Changes to services or global names only fully apply after you restart the server (**Luau: Reload Language Server**). If the file is not valid, the server shows `fills.lsp is invalid: ...` and keeps the previous settings.

## Color pickers

A function whose declaration has a `--![TakeColor]` comment on the line above it takes a color, so every call to it with constant arguments shows a color swatch. Click the swatch to open VS Code's color picker; picking a color rewrites the call's color arguments in the same format and keeps any arguments after them.

```lua
--![TakeColor]
local function setTint(r: number, g: number, b: number, alpha: number)
end

setTint(255, 120, 0, 0.5)
```

The attribute works on a `local function`, `function Module.name`, `function Module:name`, a function-typed field in a `type` (called as `object.name(...)` or `object:name(...)`), and in definition files on `declare function`, on a field of a `declare Name: { ... }` table and on a method of a `declare extern type ... with` block. Shade's `types.d.luau` marks the `Color3` constructors this way.

A format in parentheses says how the arguments describe the color:

| Attribute | Arguments |
| --- | --- |
| `--![TakeColor]` or `--![TakeColor(RGB)]` | Red, green and blue from 0 to 255 |
| `--![TakeColor(Unit)]` | Red, green and blue from 0 to 1 |
| `--![TakeColor(HSV)]` | Hue, saturation and value from 0 to 1 |
| `--![TakeColor(Hex)]` | One string such as `"#ff8800"` |

Calls are matched by name, so a method attribute applies to every method with that name. Swatches only appear when the color arguments are written as numbers or a string, not variables.

## VS Code settings

When Studio creates a project, it writes this `.vscode/settings.json`:

```json
{
  "luau-lsp.platform.type": "standard",
  "luau-lsp.sourcemap.enabled": false,
  "luau-lsp.types.definitionFiles": ["types.d.luau"]
}
```

These settings matter for Shade:

- `luau-lsp.types.definitionFiles` maps names to definitions files. Paths are relative to the first workspace folder. Without `types.d.luau` here, the server has no Shade types. The setting is declared as an object, so VS Code may underline the list form Studio writes. Both forms work. The object form looks like this:

  ```json
  {
    "luau-lsp.types.definitionFiles": {
      "shade": "types.d.luau",
      "game": "game-types.d.luau"
    }
  }
  ```

- `luau-lsp.platform.type` takes `standard`, `roblox` or `custom`. A `fills.lsp` at the workspace root always selects the custom platform, whatever this setting says. Setting it to `custom` forces the custom platform. If `fills.lsp` is then missing, the server reports that it could not read it. The extension never downloads Roblox definitions for a folder that has `fills.lsp`.
- `luau-lsp.sourcemap.enabled` and `luau-lsp.sourcemap.autogenerate` control Rojo sourcemap generation. The extension never runs Rojo for a folder with `fills.lsp`, and the custom platform loads its tree file whatever these settings say. With `enabled` set to `false`, as Studio writes it, the extension does not start Rojo even before `fills.lsp` exists. **Luau: Regenerate Sourcemap** does nothing in a Shade project.
- `luau-lsp.sourcemap.sourcemapFile` is only used when `fills.lsp` has no `tree` field.
- `luau-lsp.server.path` sets the server binary (see above).
- `luau-lsp.diagnostics.strictDatamodelTypes` has no effect here. The custom platform always uses the full instance types in diagnostics.
- `luau.trace.server` set to `messages` or `verbose` logs the server's traces to the output channel.

## Troubleshooting

### Requires are typed as `any`

Check these in order:

1. `fills.lsp` is at the root of the folder open in VS Code. Without it, the server treats the project as plain Luau.
2. The server started after `fills.lsp` existed. The server picks its platform once, when it starts. If Studio created `fills.lsp` while VS Code was open, reload.
3. The module is in `sourcemap.json`. The file only holds the scene that is open in Studio, plus the shared and server trees. Scripts in other scenes are not in it. Open that scene in Studio, or wait a second after adding a script.
4. The required instance is a `ModuleScript`, or another class listed in `moduleClasses`.
5. No definitions file declares `require` (see the next section).

### Never `declare function require` in typedefs

Luau's built-in `require` is what resolves modules through the tree. A `declare function require` in any definitions file replaces it, and then every require becomes `any`. Shade's generated `types.d.luau` never declares it. Keep it out of your own definitions files too.

### No Shade types at all

If `game` or Shade classes are unknown, `types.d.luau` was not loaded. Look for this warning: `Definitions file '...' at ... does not exist, types will not be provided from this file`. To fix it, open the project in Studio or run `shade_studio --write-types MyGame`. Then check `luau-lsp.types.definitionFiles`.

### "Could not load the tree file"

The warning `Could not load the tree file sourcemap.json ... Instance types are unavailable` means `sourcemap.json` is missing. Open the project in Studio, or run `shade_studio ipc MyGame sourcemap '{}'` while Studio has it open, then reload.

### Reload the window

Reload after any of these:

- `fills.lsp` appears for the first time.
- `types.d.luau` changes, for example after updating Shade. The server says: `Detected changes to global definitions files. Please reload your workspace for this to take effect`.
- Services or global names change in `fills.lsp`.
- `luau-lsp.types.*`, `luau-lsp.platform.type` or `luau-lsp.server.*` change. The extension offers a reload button.

To reload, run **Luau: Reload Language Server** or **Developer: Reload Window** from the Command Palette.

### Check the output channel

Open **View > Output** and pick **Luau Language Server**. The channel holds the server's log. It includes the `fills.lsp changed` notice and warnings for `types` paths that match no tree node. Errors in `fills.lsp` and server path warnings appear as pop-up notifications instead.

With `"luau.trace.server": "messages"`, the line `workspace: custom platform enabled through fills.lsp` confirms that the Shade platform is active.

## Upstream luau-lsp

The Shade extension is a fork of luau-lsp:

- Source: [github.com/JohnnyMorganz/luau-lsp](https://github.com/JohnnyMorganz/luau-lsp)
- VS Code extension: [Luau Language Server on the Marketplace](https://marketplace.visualstudio.com/items?itemName=JohnnyMorganz.luau-lsp)

Use the upstream extension for plain Luau outside Shade, and for Roblox projects, for example with Rojo. Without a `fills.lsp`, the Shade build behaves like upstream luau-lsp. However, the Shade build only changes with Shade releases, while upstream updates from the Marketplace. The upstream server does not read `fills.lsp`, so it cannot type a Shade project's instance tree or its instance requires.

Do not enable both extensions at the same time for a Shade project. They use the same `luau-lsp.*` settings and commands, and both start a server for the same `.luau` files. In the Extensions view, choose **Disable (Workspace)** on the one you don't want: the upstream extension in Shade projects, and the Shade extension in Roblox projects.

If you see Roblox classes in a Shade project, Roblox definitions were loaded. Usually that means the upstream extension is active. It can also mean `fills.lsp` is missing while `luau-lsp.platform.type` is `roblox`.
