# Scripts

Scripts hold Luau code. A [Script](#script) runs on its own when the game starts; a [ModuleScript](#modulescript) runs when something requires it and hands back a value. The code lives in `.luau` files in the project, and the script instance points at its file.

## BaseScript

The abstract base class of [Script](#script) and [ModuleScript](#modulescript). Inherits from [BaseInstance](instance.md#baseinstance).

Inside a script, the `script` global is the script instance itself, so `script.Parent` and `script:GetAttribute("Speed")` work. Every script gets its own global environment on top of the shared, read-only globals; `_G` is `nil` (use [MemoryService](services/MemoryService.md) for shared tables). See [globals](globals.md).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| SourcePath | `string` | `""` | Path of the source file, relative to the project root, with `/` separators. Backslashes are turned into `/`. Studio sets it; you rarely set it yourself. A script with an empty SourcePath fails to run with "has no SourcePath". |

### Source files

Studio keeps each script's file in a place that mirrors the instance tree, and moves the files when you save. Renaming a script, or a folder that holds scripts, renames the files right away. Deleting a script moves its file to the project's trash, and undo brings it back.

| Script inside | File |
| --- | --- |
| GameScriptService | `scripts/<Scene>/<path>/Name.luau` |
| GameModuleService | `scripts/Shared/<path>/Name.luau` |
| ServerScriptService | `scripts/Server/<path>/Name.luau` |
| Another service, such as Workspace | `scripts/<Scene>/<Service>/<path>/Name.luau` |

`<path>` is the names of the instances between the service and the script. A script that has scripts inside it uses `Name/init.luau`. When two scripts would get the same file, the second gets a number, such as `Main2.luau`.

A service or [SyncFolder](instance.md#syncfolder) with a `DefaultPath` stores its scripts under that folder instead, as `Name.script.luau` for a Script and `Name.luau` for a ModuleScript, with `init.script.luau` or `init.luau` for scripts that have children. Server threads use their own suffixes everywhere: `Name.Server.luau` for a [ServerScript](classes/ServerScript.md) and `Name.S.luau` for a [SpawnableScript](classes/SpawnableScript.md); see [Server threads](../server-threads.md).

Compiled games ship the scripts as Luau bytecode inside the game's encrypted data pack.

It adds no methods or events.

Scripts can expose settings as editable fields in Studio with `script.Expose`, run code every frame with `script.Update`, and BehaviourScripts (`.b.luau`) can be attached to any instance except scripts. `DenyExternalEditing` (on by default) keeps other code from reading or changing a script's exposed values, and `script:BindGetter`/`script:BindSetter` define what `:Get(...)`/`:Set(...)` do. See [Exposed fields and behaviours](behaviours.md).

## Script

Code that runs by itself. Inherits from [BaseScript](#basescript).

When the game starts, the client runs every enabled Script inside [GameScriptService](services/GameScriptService.md), and the server runs every enabled Script inside [ServerScriptService](services/ServerScriptService.md), folders included. Scripts anywhere else, such as in Workspace, don't run. Each Script runs in its own coroutine, and an error in one doesn't stop the others; errors go to the Output.

Each scene gets a fresh script runtime, so switching scenes starts the new scene's scripts from scratch. When a Script is destroyed, the signal connections it made are released.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Whether the script runs. It is read once, when the game starts; changing it later doesn't start or stop the script. |

```lua
print("Hello from", script.Name)

local part = workspace:WaitForChild("Spinner")
game:GetService("RunService").Heartbeat:BindAction("spin", function(deltaTime)
	part.CFrame = part.CFrame * CFrame.Angles(0, deltaTime, 0)
end)
```

It adds no methods or events.

## ModuleScript

Code that runs once, the first time it is required, and returns one value that every `require` of it then shares. Inherits from [BaseScript](#basescript).

Shared modules go in [GameModuleService](services/GameModuleService.md), which exists on both the client and the server. A ModuleScript anywhere else can still be required by passing the instance. When the game starts, every ModuleScript's file is read and compiled in the background, so the first `require` rarely waits for the disk.

```lua
local Greeter = {}

function Greeter.greet(name: string): string
	return `Hello from {name}!`
end

return Greeter
```

It adds no properties, methods or events.

### Requiring a module

`require(module: ModuleScript | string): any`

Runs the module if it hasn't run yet and returns its value. The argument is either:

- a ModuleScript instance, such as `require(script.Parent.Utils)`, or
- a path inside GameModuleService, with `/` or `.` between names: `require("Utils/Math")` and `require("Utils.Math")` both find `GameModuleService.Utils.Math`.

```lua
local modules = game:GetService("GameModuleService")
local Greeter = require(modules:WaitForChild("Greeter"))
local Math = require("Utils/Math")

print(Greeter.greet(script.Name))
```

Rules:

- The module runs once per runtime. Later `require` calls get the same value, even from other scripts.
- `require` yields the calling coroutine while the module loads and runs. If the module itself yields, for example with `task.wait`, every script requiring it waits too.
- The module must return exactly one value. Returning none, or more than one, is an error.
- If the module raises an error, `require` raises "Requested module experienced an error while loading: ..." with the original message. Later requires of the same module fail the same way.
- Requiring something that isn't a ModuleScript, or a path that isn't found in GameModuleService, raises an error.
- Two modules that require each other while loading raise "Cyclic require detected".

Studio writes a `sourcemap.json` for the open scene and the shared and server trees, so luau-lsp can follow instance requires like `require(script.Parent.Utils)` and type the result.
