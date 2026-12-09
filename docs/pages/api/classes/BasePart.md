# BasePart

The abstract base class of every physical part: [Part](Part.md), [MeshPart](MeshPart.md) and [Union](Union.md).

- **Inherits:** [BaseInstance](BaseInstance.md) › **BasePart**
- **Inherited by:** [MeshPart](MeshPart.md), [Part](Part.md), [Union](Union.md)
- **Abstract:** it can't be created. It describes what the classes that inherit it share.

Parts inside [Workspace](Workspace.md) are drawn and simulated. Parts in [RenderedStorage](RenderedStorage.md) are kept loaded but not shown. Parts anywhere else are just data.

A part parented to another part moves with it: changing the parent's `CFrame` moves every descendant part by the same amount. For physics, a part and the parts inside it form one rigid assembly, and an enabled [Weld](Weld.md) joins two assemblies into one. An assembly with any anchored part doesn't move; the others fall and collide.

Collision groups decide which parts collide. Groups are registered on [PhysicsService](PhysicsService.md), at most 32 of them, and `Default` always exists. Studio edits them in the Collision Groups window on the Modelling tab.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on BasePart too. They are listed on those pages and not repeated here.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CFrame | [CFrame](../datatypes.md#cframe) | `CFrame.identity` | Position and rotation of the part's center in world space. Descendant parts move along. |
| Position | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | The position part of `CFrame`. Setting it keeps the rotation. Not saved on its own. |
| Orientation | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | Rotation in degrees around X, Y and Z, applied in Y, X, Z order. Setting it keeps the position. Not saved on its own. |
| Pivot | [CFrame](../datatypes.md#cframe) | `CFrame.identity` | The pivot point relative to the part's `CFrame`. `GetPivot` and `PivotTo` use it. Studio edits it with Pivot editing on the Modelling tab. |
| Size | [Vector3](../datatypes.md#vector3) | `Vector3.new(4, 1, 2)` | Size in studs. Each axis is at least 0.001. |
| Color | [Color3](../datatypes.md#color3) | `Color3.fromRGB(163, 162, 165)` | Base color. A [Material](Material.md) or [Texture](Texture.md) color multiplies it. |
| Transparency | `number` | `0` | 0 is opaque, 1 is invisible (clamped to 0 to 1). Transparent parts cast lighter shadows. Raycasts skip parts at 1 unless `IncludeTransparent` is set. |
| Material | [Material](Material.md)`?` | `nil` | The surface look. The Material instance can live anywhere in the tree, and several parts can share one. |
| CastShadow | `boolean` | `true` | Whether the part casts shadows. |
| Anchored | `boolean` | `false` | An anchored part is fixed in place and holds its whole assembly still. |
| Locked | `boolean` | `false` | Locked parts can't be picked or box-selected in Studio's viewport. It has no effect in a running game. |
| CanCollide | `boolean` | `true` | Whether physics pushes other parts out of this one. A part with `false` still detects touches while `CanTouch` is on. With both off the part has no physics collider at all: nothing collides with or touches it, but raycasts and the mouse still find it while `CanQuery` is on, and an unanchored part still adds its mass to its assembly. |
| CanTouch | `boolean` | `true` | Whether this part fires `Touched` and `TouchEnded`. |
| CanQuery | `boolean` | `true` | Whether `Workspace:Raycast`, the mouse's `Hit`/`Target`, InputSinkDetectors and the overlap queries (`GetPartBoundsInBox`, `GetPartBoundsInRadius`, `GetPartsInPart`) can find this part. Studio can still select it. |
| CollisionGroup | `string` | `"Default"` | Name of the part's collision group. Names use letters, digits, spaces, `-` and `_`, up to 50 characters, with no spaces at the ends. An empty string sets `"Default"`. A name that isn't registered acts like `Default`. |
| AssemblyLinearVelocity | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | Velocity of the part's assembly in studs per second. Physics writes it to every part of the assembly. Set it to launch or stop the assembly; for an assembly of several parts, set it on the root part (the first anchored part, otherwise the part that comes first in the Workspace tree). *Not saved.* |
| Force | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | A constant world-space force on the part's assembly, applied every physics step. The forces of all parts in an assembly add up. Anchored assemblies ignore it. |

## Methods

| Method | Description |
| --- | --- |
| [GetPivot](#getpivot)`(): CFrame` | Returns the pivot in world space: `CFrame * Pivot`. |
| [PivotTo](#pivotto)`(target: CFrame): ()` | Moves the part so its pivot ends up at `target`. |
| [ApplyImpulse](#applyimpulse)`(impulse: Vector3): ()` | Adds a one-time push to the part's assembly. |
| [ApplyAngularImpulse](#applyangularimpulse)`(impulse: Vector3): ()` | Adds a one-time spin to the part's assembly around its center of mass. |

### GetPivot

```lua
BasePart:GetPivot(): CFrame
```

Returns the pivot in world space: `CFrame * Pivot`.

### PivotTo

```lua
BasePart:PivotTo(target: CFrame): ()
```

Moves the part so its pivot ends up at `target`. Descendant parts move along.

```lua
local door = workspace.Door
door:PivotTo(door:GetPivot() * CFrame.Angles(0, math.rad(90), 0))
```

### ApplyImpulse

```lua
BasePart:ApplyImpulse(impulse: Vector3): ()
```

Adds a one-time push to the part's assembly. On the next physics step its velocity changes by `impulse` divided by the assembly's mass. Impulses added in the same frame add up. Anchored assemblies ignore it.

```lua
workspace.Crate:ApplyImpulse(Vector3.new(0, 400, 0))
```

### ApplyAngularImpulse

```lua
BasePart:ApplyAngularImpulse(impulse: Vector3): ()
```

Adds a one-time spin to the part's assembly around its center of mass. The axis is the direction of `impulse`, and the change in spin is `impulse` divided by the assembly's rotational inertia, so bigger and heavier assemblies turn less. Impulses added in the same frame add up. Anchored assemblies ignore it.

```lua
local boat = workspace.Boat
boat:ApplyAngularImpulse(Vector3.new(0, 2000, 0))
```

## Events

| Event | Handler receives | Description |
| --- | --- | --- |
| [Touched](#touched) | `otherPart: BasePart` | Fires when another part starts touching this one. |
| [TouchEnded](#touchended) | `otherPart: BasePart` | Fires when another part stops touching this one. |

### Touched

```lua
BasePart.Touched: GameBindableInput<BasePart>
```

The handler receives `otherPart: BasePart`.

Fires when another part starts touching this one. It only fires while the game runs, for parts in Workspace, and only on parts whose `CanTouch` is `true`. Parts with `CanCollide` set to `false` still fire it when something passes through them. At least one of the two parts must be unanchored: anchored parts never touch each other, even when a script moves one into another.

```lua
local pad = workspace.JumpPad
pad.Touched:BindAction("launch", function(other)
	if not other.Anchored then
		other.AssemblyLinearVelocity = Vector3.new(0, 80, 0)
	end
end)
```

### TouchEnded

```lua
BasePart.TouchEnded: GameBindableInput<BasePart>
```

The handler receives `otherPart: BasePart`.

Fires when another part stops touching this one. Same rules as `Touched`.

## Example

```lua
local part = Instance.new("Part")
part.Size = Vector3.new(4, 1, 4)
part.Position = Vector3.new(0, 10, 0)
part.Color = Color3.fromRGB(255, 120, 0)
part.Parent = workspace

local physics = game:GetService("PhysicsService")
physics:RegisterCollisionGroup("Ghosts")
physics:CollisionGroupSetCollidable("Ghosts", "Default", false)
part.CollisionGroup = "Ghosts"
```

## See also

- [World › BasePart](../world.md#basepart)
