# Script

Code that runs by itself.

- **Inherits:** [BaseInstance](BaseInstance.md) › [BaseScript](BaseScript.md) › **Script**
- **Creatable:** `Instance.new("Script")`. Studio's Insert menu lists it under Scripting.

When the game starts, the client runs every enabled Script inside [GameScriptService](GameScriptService.md), and the server runs every enabled Script inside [ServerScriptService](ServerScriptService.md), folders included. Scripts anywhere else, such as in Workspace, don't run. Each Script runs in its own coroutine, and an error in one doesn't stop the others; errors go to the Output.

Each scene gets a fresh script runtime, so switching scenes starts the new scene's scripts from scratch. When a Script is destroyed, the signal connections it made are released.

Also has everything from [BaseScript](BaseScript.md): the properties, methods and events of BaseScript and the classes above it work on Script too. They are listed on those pages and not repeated here. Script adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Whether the script runs. It is read once, when the game starts; changing it later doesn't start or stop the script. |

## Example

```lua
print("Hello from", script.Name)

local part = workspace:WaitForChild("Spinner")
game:GetService("RunService").Heartbeat:BindAction("spin", function(deltaTime)
	part.CFrame = part.CFrame * CFrame.Angles(0, deltaTime, 0)
end)
```

## See also

- [Scripts › Script](../scripts.md#script)
