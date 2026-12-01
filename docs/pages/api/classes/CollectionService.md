# CollectionService

CollectionService finds instances by tag and tells you when tagged instances enter or leave the game.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **CollectionService**
- **Service:** get it with `game:GetService("CollectionService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Shared: game and server scripts. Each scene tree and the server tree has one.
- **Hidden:** Studio's Explorer doesn't show it.

It works like Roblox's CollectionService. It is hidden and exists on the client and on the server.

Every instance has a list of tags: short strings such as `"Enemy"` or `"Lava"`. Add them in Studio (Properties > Tags, above Attributes) or from scripts with [`Instance:AddTag`](../instance.md#addtag). Tags are saved with scenes and models and copied by `Clone`.

An instance counts as tagged in the game while it is a descendant of `game`. Instances that are not parented to anything, or that were destroyed, are never returned by `GetTagged`.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on CollectionService too. They are listed on those pages and not repeated here. CollectionService adds no properties or events of its own.

## Methods

| Method | Description |
| --- | --- |
| [AddTag](#addtag)`(instance: Instance, tag: string): ()` | *Overrides the method from [BaseInstance](BaseInstance.md).* Same as `instance:AddTag(tag)`. |
| [RemoveTag](#removetag)`(instance: Instance, tag: string): boolean` | *Overrides the method from [BaseInstance](BaseInstance.md).* Same as `instance:RemoveTag(tag)`. |
| [HasTag](#hastag)`(instance: Instance, tag: string): boolean` | *Overrides the method from [BaseInstance](BaseInstance.md).* Same as `instance:HasTag(tag)`. |
| [GetTags](#gettags)`(instance: Instance): { string }` | *Overrides the method from [BaseInstance](BaseInstance.md).* Same as `instance:GetTags()`. |
| [GetTagged](#gettagged)`(tag: string): { Instance }` | Returns every instance in the game with this tag. |
| [GetAllTags](#getalltags)`(): { string }` | Returns every tag used by an instance in the game, sorted, without duplicates. |
| [GetInstanceAddedSignal](#getinstanceaddedsignal)`(tag: string): GameBindableInput<Instance>` | Returns a signal that fires with the instance when it gets the tag while in the game, or when an instance with the tag (or with a tagged descendant) is parented into the game. |
| [GetInstanceRemovedSignal](#getinstanceremovedsignal)`(tag: string): GameBindableInput<Instance>` | Returns a signal that fires with the instance when it loses the tag while in the game, or when a tagged instance leaves the game (it is unparented, moved out of `game`, or destroyed). |

### AddTag

```lua
CollectionService:AddTag(instance: Instance, tag: string): ()
```

*Overrides the method from [BaseInstance](BaseInstance.md).*

Same as `instance:AddTag(tag)`.

### RemoveTag

```lua
CollectionService:RemoveTag(instance: Instance, tag: string): boolean
```

*Overrides the method from [BaseInstance](BaseInstance.md).*

Same as `instance:RemoveTag(tag)`.

### HasTag

```lua
CollectionService:HasTag(instance: Instance, tag: string): boolean
```

*Overrides the method from [BaseInstance](BaseInstance.md).*

Same as `instance:HasTag(tag)`.

### GetTags

```lua
CollectionService:GetTags(instance: Instance): { string }
```

*Overrides the method from [BaseInstance](BaseInstance.md).*

Same as `instance:GetTags()`.

### GetTagged

```lua
CollectionService:GetTagged(tag: string): { Instance }
```

Returns every instance in the game with this tag.

```lua
local CollectionService = game:GetService("CollectionService")

for _, lava in CollectionService:GetTagged("Lava") do
	lava.Color = Color3.fromRGB(255, 80, 0)
end
```

### GetAllTags

```lua
CollectionService:GetAllTags(): { string }
```

Returns every tag used by an instance in the game, sorted, without duplicates.

### GetInstanceAddedSignal

```lua
CollectionService:GetInstanceAddedSignal(tag: string): GameBindableInput<Instance>
```

Returns a signal that fires with the instance when it gets the tag while in the game, or when an instance with the tag (or with a tagged descendant) is parented into the game. Instances that were already tagged before you connected do not fire it; handle them with `GetTagged` first.

```lua
local CollectionService = game:GetService("CollectionService")

local function setupCoin(coin)
	coin.Touched:BindAction("collect", function()
		coin:Destroy()
	end)
end

for _, coin in CollectionService:GetTagged("Coin") do
	setupCoin(coin)
end
CollectionService:GetInstanceAddedSignal("Coin"):BindAction("setup", setupCoin)
```

### GetInstanceRemovedSignal

```lua
CollectionService:GetInstanceRemovedSignal(tag: string): GameBindableInput<Instance>
```

Returns a signal that fires with the instance when it loses the tag while in the game, or when a tagged instance leaves the game (it is unparented, moved out of `game`, or destroyed).

## Notes

- The client and the server each have their own game, so each side only sees its own tagged instances.
- Studio's edit tree is a game too: plugins can use CollectionService on the scene being edited.
- `GetTagged` and `GetAllTags` walk the game tree on each call. Cache the result in hot loops and keep it up to date with the added and removed signals.

## Example

```lua
local collectionService = game:GetService("CollectionService")
```

## See also

- [CollectionService guide](../services/CollectionService.md)
