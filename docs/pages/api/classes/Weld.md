# Weld

Holds two parts at a fixed offset from each other.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Weld**
- **Creatable:** `Instance.new("Weld")`. Studio's Insert menu lists it under Constraints.

Only welds inside [Workspace](Workspace.md) take effect. The weld keeps `Part1` at `Part0.CFrame * C0 * C1:Inverse()`. Setting `Part0` or `Part1` captures the current offset: once both are set, `C0` becomes `Part0.CFrame:Inverse() * Part1.CFrame` and `C1` becomes `CFrame.identity`, so the parts stay where they are.

In edit mode Studio solves welds directly, which is how welded parts follow animated rigs. During play, welds in an assembly with an anchored part are solved the same way, and welds between unanchored parts join them into one physics body.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Weld too. They are listed on those pages and not repeated here. Weld adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Part0 | [BasePart](BasePart.md)`?` | `nil` | The part that leads. |
| Part1 | [BasePart](BasePart.md)`?` | `nil` | The part that follows. A weld whose two parts are the same part does nothing. |
| C0 | [CFrame](../datatypes.md#cframe) | `CFrame.identity` | Offset from `Part0`. |
| C1 | [CFrame](../datatypes.md#cframe) | `CFrame.identity` | Offset from `Part1`. |
| Enabled | `boolean` | `true` | A disabled weld is ignored. |

## Example

```lua
local weld = Instance.new("Weld")
weld.Part0 = workspace.Cart
weld.Part1 = workspace.Crate
weld.Parent = workspace.Cart
```

## See also

- [World › Weld](../world.md#weld)
