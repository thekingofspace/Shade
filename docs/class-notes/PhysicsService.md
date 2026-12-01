PhysicsService manages collision groups.

A group is a name that parts join through their `CollisionGroup` property, and each pair of groups either collides or does not. It exists in scene trees and runs on the client. Groups are saved with the scene.

Rules:

- The `Default` group always exists. It cannot be removed or renamed. Parts start in it.
- There can be at most 32 groups, `Default` included.
- Group names use letters, digits, spaces, `-` and `_`, up to 50 characters, with no space at the start or end.
- Every pair of groups collides until you turn it off. A group can also be set not to collide with itself.
- A part whose `CollisionGroup` names a group that does not exist acts as if it were in `Default`.

Groups affect physics collisions between [BaseParts](BasePart.md) and the `CollisionGroup` filter of [OverlapParams](../services/Workspace.md#overlapparams). In Studio you can also edit groups in the Collision Groups window on the Modelling tab.

## Properties

### CollisionGroupData

The groups and the pairs that do not collide, encoded as text. It is how groups are saved. Use the methods below instead of editing it.

## Methods

### RegisterCollisionGroup

Adds a group. Registering a name that already exists does nothing. It raises an error for an invalid name or when 32 groups already exist.

```lua
local PhysicsService = game:GetService("PhysicsService")
PhysicsService:RegisterCollisionGroup("Players")
PhysicsService:RegisterCollisionGroup("Ghosts")
workspace.Ghost.CollisionGroup = "Ghosts"
```

### UnregisterCollisionGroup

Removes a group and its collision settings. Parts in that group move to `Default`. Removing `Default` raises an error. Removing a name that does not exist does nothing.

```lua
local PhysicsService = game:GetService("PhysicsService")
PhysicsService:UnregisterCollisionGroup("Ghosts")
```

### RenameCollisionGroup

Renames a group. Its collision settings are kept and parts in it are moved to the new name. It raises an error when `from` does not exist, when `to` is taken or invalid, or when `from` is `Default`.

```lua
local PhysicsService = game:GetService("PhysicsService")
PhysicsService:RenameCollisionGroup("Ghosts", "Spirits")
```

### CollisionGroupSetCollidable

Sets whether parts in group `a` collide with parts in group `b`. `a` and `b` can be the same group. Both groups must exist.

```lua
local PhysicsService = game:GetService("PhysicsService")
PhysicsService:CollisionGroupSetCollidable("Ghosts", "Default", false)
PhysicsService:CollisionGroupSetCollidable("Ghosts", "Ghosts", false)
```

### CollisionGroupsAreCollidable

Returns whether the two groups collide. It raises an error when either group does not exist.

```lua
local PhysicsService = game:GetService("PhysicsService")
print(PhysicsService:CollisionGroupsAreCollidable("Players", "Ghosts"))
```

### IsCollisionGroupRegistered

Returns whether a group with this name exists.

```lua
local PhysicsService = game:GetService("PhysicsService")
if not PhysicsService:IsCollisionGroupRegistered("Players") then
	PhysicsService:RegisterCollisionGroup("Players")
end
```

### GetRegisteredCollisionGroups

Returns the names of all groups in the order they were added. `Default` is always first.

```lua
local PhysicsService = game:GetService("PhysicsService")
for _, name in PhysicsService:GetRegisteredCollisionGroups() do
	print(name)
end
```
