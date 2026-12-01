# PhysicsObject

Tunes how a part moves in physics.

- **Inherits:** [BaseInstance](BaseInstance.md) › **PhysicsObject**
- **Creatable:** `Instance.new("PhysicsObject")`. Studio's Insert menu lists it under Physics.
- **Parent:** Studio's Insert menu offers it inside a [BasePart](BasePart.md).

Put it inside a [BasePart](BasePart.md).

Wind pushes in proportion to the part's size and to how much faster the wind is than the part. Friction holds heavy parts in place until the wind is strong enough.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on PhysicsObject too. They are listed on those pages and not repeated here. PhysicsObject adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Turns the settings off. |
| Mass | `number` | `0` | Mass of the part. 0 uses its volume. |
| Weight | `number` | `1` | Gravity multiplier for the part's assembly. 0 floats, 2 falls twice as fast. |
| Bounciness | `number` | `0.3` | 0 to 1. How much speed is kept when it hits something. |
| Friction | `number` | `0.5` | 0 to 2. How much it grips surfaces. |
| Drag | `number` | `0.05` | Air resistance. Slows movement and spinning. |
| WindInfluence | `number` | `1` | How strongly [Workspace.Wind](../services/Workspace.md#properties) pushes the part. 0 ignores wind. |
| Buoyancy | `number` | `1.5` | How strongly water pushes the part up, compared with its weight when fully under water. Above 1 floats, 1 hovers in place, below 1 sinks. 0 ignores water. |
| InWater | `boolean` | `false` | `true` while part of the part is under voxel water. *Read only.* *Not saved.* |

## Floating

Parts with a PhysicsObject float in voxel water, which is any chunk drawn with a [WaveModifier](WaveModifier.md). Water pushes up on each corner of the part separately, following the moving waves, so parts bob, tilt and roll with them. Water also drags on the part, so it settles instead of bouncing forever. A part rides at the depth where its `Buoyancy` balances its assembly's weight: with `Buoyancy` 2 and no other weight, a box floats half under water. Parts welded to a floating part add weight but don't float themselves unless they have their own PhysicsObject.

A part that drops into water fast fires [VoxelService.Splash](../services/VoxelService.md#splash), and every floating part leaves foam and a wake on the water. See [Water](../voxels.md#water).

```lua
local raft = Instance.new("Part")
raft.Size = Vector3.new(6, 1, 6)
raft.Position = Vector3.new(0, 10, 0)
raft.Parent = workspace
local physics = Instance.new("PhysicsObject")
physics.Buoyancy = 2.5
physics.Parent = raft
```

```lua
local leaf = Instance.new("Part")
leaf.Size = Vector3.new(1, 0.1, 1)
leaf.Position = Vector3.new(0, 10, 0)
leaf.Parent = workspace
local physics = Instance.new("PhysicsObject")
physics.Weight = 0.2
physics.Drag = 2
physics.WindInfluence = 4
physics.Parent = leaf
workspace.Wind = Vector3.new(40, 0, 0)
```

## Example

```lua
local physicsObject = Instance.new("PhysicsObject")
```

## See also

- [World › PhysicsObject](../world.md#physicsobject)
