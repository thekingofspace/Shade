Holds two parts at a fixed offset from each other.

Only welds inside [Workspace](Workspace.md) take effect. The weld keeps `Part1` at `Part0.CFrame * C0 * C1:Inverse()`. Setting `Part0` or `Part1` captures the current offset: once both are set, `C0` becomes `Part0.CFrame:Inverse() * Part1.CFrame` and `C1` becomes `CFrame.identity`, so the parts stay where they are.

In edit mode Studio solves welds directly, which is how welded parts follow animated rigs. During play, welds in an assembly with an anchored part are solved the same way, and welds between unanchored parts join them into one physics body.

## Properties

### Part0

The part that leads.

### Part1

The part that follows. A weld whose two parts are the same part does nothing.

### C0

Offset from `Part0`.

### C1

Offset from `Part1`.

### Enabled

A disabled weld is ignored.

## Example

```lua
local weld = Instance.new("Weld")
weld.Part0 = workspace.Cart
weld.Part1 = workspace.Crate
weld.Parent = workspace.Cart
```
