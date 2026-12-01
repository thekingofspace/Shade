# ModuleScript

Code that runs once, the first time it is required, and returns one value that every `require` of it then shares.

- **Inherits:** [BaseInstance](BaseInstance.md) › [BaseScript](BaseScript.md) › **ModuleScript**
- **Creatable:** `Instance.new("ModuleScript")`. Studio's Insert menu lists it under Scripting.

Shared modules go in [GameModuleService](GameModuleService.md), which exists on both the client and the server. A ModuleScript anywhere else can still be required by passing the instance. When the game starts, every ModuleScript's file is read and compiled in the background, so the first `require` rarely waits for the disk.

Also has everything from [BaseScript](BaseScript.md): the properties, methods and events of BaseScript and the classes above it work on ModuleScript too. They are listed on those pages and not repeated here. ModuleScript adds no properties, methods or events of its own.

## Requiring a module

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

## Example

```lua
local Greeter = {}

function Greeter.greet(name: string): string
	return `Hello from {name}!`
end

return Greeter
```

## See also

- [Scripts › ModuleScript](../scripts.md#modulescript)
