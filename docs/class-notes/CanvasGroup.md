A container that tints and fades everything inside it at once.

It always clips its children. A new CanvasGroup has `ClipsDescendants` set to true.

Each element is still drawn on its own, so where two children overlap, both show through when faded.

## Properties

### GroupColor3

Multiplied with the colors of the group and all its descendants.

### GroupTransparency

Fades the group and all its descendants together (0 to 1).

## Example

```lua
local tweens = game:GetService("TweenService")
tweens:Create(menu, 0.3, { GroupTransparency = 1 }):Play()
```
