# PhysicsService

PhysicsService manages collision groups.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **PhysicsService**
- **Service:** get it with `game:GetService("PhysicsService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Game: game (client) scripts only. Each scene tree has one.
- **Hidden:** Studio's Explorer doesn't show it.

A group is a name that parts join through their `CollisionGroup` property, and each pair of groups either collides or does not. It exists in scene trees and runs on the client. Groups are saved with the scene.

Rules:

- The `Default` group always exists. It cannot be removed or renamed. Parts start in it.
- There can be at most 32 groups, `Default` included.
- Group names use letters, digits, spaces, `-` and `_`, up to 50 characters, with no space at the start or end.
- Every pair of groups collides until you turn it off. A group can also be set not to collide with itself.
- A part whose `CollisionGroup` names a group that does not exist acts as if it were in `Default`.

Groups affect physics collisions between [BaseParts](BasePart.md) and the `CollisionGroup` filter of [OverlapParams](../services/Workspace.md#overlapparams). In Studio you can also edit groups in the Collision Groups window on the Modelling tab.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on PhysicsService too. They are listed on those pages and not repeated here. PhysicsService adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CollisionGroupData | `string` | `"Default;"` | The groups and the pairs that do not collide, encoded as text. It is how groups are saved. Use the methods below instead of editing it. *Hidden from Studio's Properties panel.* |

## Methods

| Method | Description |
| --- | --- |
| [RegisterCollisionGroup](#registercollisiongroup)`(name: string): ()` | Adds a group. |
| [UnregisterCollisionGroup](#unregistercollisiongroup)`(name: string): ()` | Removes a group and its collision settings. |
| [RenameCollisionGroup](#renamecollisiongroup)`(from: string, to: string): ()` | Renames a group. |
| [CollisionGroupSetCollidable](#collisiongroupsetcollidable)`(a: string, b: string, collidable: boolean): ()` | Sets whether parts in group `a` collide with parts in group `b`. |
| [CollisionGroupsAreCollidable](#collisiongroupsarecollidable)`(a: string, b: string): boolean` | Returns whether the two groups collide. |
| [IsCollisionGroupRegistered](#iscollisiongroupregistered)`(name: string): boolean` | Returns whether a group with this name exists. |
| [GetRegisteredCollisionGroups](#getregisteredcollisiongroups)`(): { string }` | Returns the names of all groups in the order they were added. |

### RegisterCollisionGroup

```lua
PhysicsService:RegisterCollisionGroup(name: string): ()
```

Adds a group. Registering a name that already exists does nothing. It raises an error for an invalid name or when 32 groups already exist.

```lua
local PhysicsService = game:GetService("PhysicsService")
PhysicsService:RegisterCollisionGroup("Players")
PhysicsService:RegisterCollisionGroup("Ghosts")
workspace.Ghost.CollisionGroup = "Ghosts"
```

### UnregisterCollisionGroup

```lua
PhysicsService:UnregisterCollisionGroup(name: string): ()
```

Removes a group and its collision settings. Parts in that group move to `Default`. Removing `Default` raises an error. Removing a name that does not exist does nothing.

```lua
local PhysicsService = game:GetService("PhysicsService")
PhysicsService:UnregisterCollisionGroup("Ghosts")
```

### RenameCollisionGroup

```lua
PhysicsService:RenameCollisionGroup(from: string, to: string): ()
```

Renames a group. Its collision settings are kept and parts in it are moved to the new name. It raises an error when `from` does not exist, when `to` is taken or invalid, or when `from` is `Default`.

```lua
local PhysicsService = game:GetService("PhysicsService")
PhysicsService:RenameCollisionGroup("Ghosts", "Spirits")
```

### CollisionGroupSetCollidable

```lua
PhysicsService:CollisionGroupSetCollidable(a: string, b: string, collidable: boolean): ()
```

Sets whether parts in group `a` collide with parts in group `b`. `a` and `b` can be the same group. Both groups must exist.

```lua
local PhysicsService = game:GetService("PhysicsService")
PhysicsService:CollisionGroupSetCollidable("Ghosts", "Default", false)
PhysicsService:CollisionGroupSetCollidable("Ghosts", "Ghosts", false)
```

### CollisionGroupsAreCollidable

```lua
PhysicsService:CollisionGroupsAreCollidable(a: string, b: string): boolean
```

Returns whether the two groups collide. It raises an error when either group does not exist.

```lua
local PhysicsService = game:GetService("PhysicsService")
print(PhysicsService:CollisionGroupsAreCollidable("Players", "Ghosts"))
```

### IsCollisionGroupRegistered

```lua
PhysicsService:IsCollisionGroupRegistered(name: string): boolean
```

Returns whether a group with this name exists.

```lua
local PhysicsService = game:GetService("PhysicsService")
if not PhysicsService:IsCollisionGroupRegistered("Players") then
	PhysicsService:RegisterCollisionGroup("Players")
end
```

### GetRegisteredCollisionGroups

```lua
PhysicsService:GetRegisteredCollisionGroups(): { string }
```

Returns the names of all groups in the order they were added. `Default` is always first.

```lua
local PhysicsService = game:GetService("PhysicsService")
for _, name in PhysicsService:GetRegisteredCollisionGroups() do
	print(name)
end
```

## Example

```lua
local physicsService = game:GetService("PhysicsService")
```

## See also

- [PhysicsService guide](../services/PhysicsService.md)
