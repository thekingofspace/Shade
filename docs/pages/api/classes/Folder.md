# Folder

A plain container for organizing instances.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Folder**
- **Inherited by:** [SarFolder](SarFolder.md), [SyncFolder](SyncFolder.md)
- **Creatable:** `Instance.new("Folder")`. Studio's Insert menu lists it under Organization.

It has no behaviour of its own.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Folder too. They are listed on those pages and not repeated here. Folder adds no properties, methods or events of its own.

## Example

```lua
local enemies = Instance.new("Folder")
enemies.Name = "Enemies"
enemies.Parent = workspace
```

## See also

- [Instances › Folder](../instance.md#folder)
