# BaseInstance

The base class of every instance: everything on this page works on parts, scripts, GUI objects and services alike.

- **Inherits:** nothing. It is the root of every class.
- **Inherited by:** every other class. See the [inheritance tree](index.md#inheritance-tree).
- **Abstract:** it can't be created. It describes what the classes that inherit it share.

In type annotations, `Instance` is an alias for `BaseInstance`, so `local part: Instance = workspace.Baseplate` and `function(child: Instance)` mean any instance.

Create instances with `Instance.new(className, parent?)` (see [globals](../globals.md)). Only creatable classes work; abstract classes, services and engine-made classes such as `Union` raise an error.

A few rules apply to every instance:

- `instance.Name`, `instance:Method()` and `instance.Event` look up properties, methods and events first. If nothing matches, the lookup falls back to a child with that name, so `workspace.Baseplate` works. A missing name raises `X is not a valid member of ...`. Use `FindFirstChild` for names that may be missing or that clash with a member.
- Assigning an unknown property, or a value of the wrong type, raises an error.
- Enum properties accept the enum item, its name as a string, or its number value: `part.Shape = Enum.PartShape.Ball`, `part.Shape = "Ball"`.
- Color3 properties also accept a hex string such as `"#ff8800"`.
- Many number properties are clamped to a range. The property tables list the range.
- Asset properties (images, meshes, shaders, animations) only accept an `AssetRef` from `game:GetService("AssetService"):GetAsset(path)` or `nil`. See [AssetService](AssetService.md).
- `tostring(instance)` returns its `Name`. `==` is true only for the same instance.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Name | `string` | The class name | The instance's name. Children are found by name. |
| ClassName | `string` | The class name | The class this instance was created from. *Read only.* |
| UUID | `string` | A new random id | A unique id. It is saved with the scene, so it stays the same between sessions. `Clone` gives the copy a new one. *Read only.* |
| Parent | [BaseInstance](BaseInstance.md)`?` | `nil` | The instance this one is inside. Set it to move the instance; set it to `nil` to take it out of the tree without destroying it. Parenting an instance to itself or one of its descendants raises an error. After `Destroy`, Parent is locked. |
| Archivable | `boolean` | `true` | When `false`, the instance and its descendants are not saved with the scene or model. `Clone` still copies it. Files loaded from [FileStorage](FileStorage.md) are not archivable. |
| Behaviour | [BehaviourScript](BehaviourScript.md)`?` | `nil` | A [BehaviourScript](BehaviourScript.md) to run for this instance while it is in a running game and `Awake`. Changing it closes the current run (`script.Closed` fires) and starts the new behaviour; clearing it just closes the run. It also clears the instance's own exposed values. Scripts, ModuleScripts and BehaviourScripts can't have one. See [BehaviourScripts](../behaviours.md#behaviourscripts). |
| BehaviourExpose | `string` | `""` | This instance's own values for its Behaviour's exposed fields, stored as JSON. Studio writes it from the **Behaviour** section of the Properties panel; it is saved with the scene and copied by `Clone`. See [Per-instance values](../behaviours.md#per-instance-values). *Hidden from Studio's Properties panel.* |
| DenyExternalEditing | `boolean` | `true` | On a script: only its own code can read or change its [Expose](../behaviours.md#denyexternalediting) values; other code uses `:Get`/`:Set`. On an instance with a Behaviour: the same for that behaviour's run; reset to `true` when the Behaviour changes. Turn it off to allow direct `Expose` access. |
| Awake | `boolean` | `true` | Whether the Behaviour runs. [More](#awake) |
| Expose | `{ [any]: any }` | — | The exposed values of a script, or of the behaviour running for this instance. Inside a script it is `script.Expose`; from other code it is `instance.Expose`, which `DenyExternalEditing` blocks unless it is off. Writes fire the script's `ExposedChanged`. On an instance without a running behaviour it is `nil`, and if the instance has no Behaviour at all, `instance.Expose` finds a child named `Expose` as usual. See [script.Expose](../behaviours.md#scriptexpose). *Luau only: not an instance property, so it isn't saved, shown in Properties or reported by `Changed`.* |

### Awake

Whether the Behaviour runs.

Setting `Awake` to `false` while the game runs closes the running behaviour: its code stops (its connections, `Update` bindings and threads are released), `script.Closed` fires instead of `Destroying`, and whatever it already changed in the game stays as it is. Setting it back to `true` starts a fresh run from the behaviour's start, with new state. Nothing is destroyed either way, so this is the way to pause a behaviour.

Set it to `false` on a template, clone the template, and set the clone's `Awake` to `true` to start it.

```lua
local enemy = workspace.Enemy
enemy.Awake = false
task.wait(5)
enemy.Awake = true
```

## Methods

| Method | Description |
| --- | --- |
| [SetAttribute](#setattribute)`(name: string, value: (boolean \| number \| string \| Vector3 \| Color3 \| CFrame)?): ()` | Stores a named value on the instance. |
| [GetAttribute](#getattribute)`(name: string): (boolean \| number \| string \| Vector3 \| Color3 \| CFrame)?` | Returns the attribute's value, or `nil` if it isn't set. |
| [GetAttributes](#getattributes)`(): { [string]: boolean \| number \| string \| Vector3 \| Color3 \| CFrame }` | Returns a new table with every attribute, keyed by name. |
| [GetAttributeChangedSignal](#getattributechangedsignal)`(name: string): GameBindableInput<()>` | Returns a signal that fires with no arguments when this one attribute changes or is removed. |
| [Get](#get)`(...: any): ...any` | Calls the getter the script bound with `script:BindGetter`, passing the arguments unchanged, and returns its results. |
| [Set](#set)`(...: any): ...any` | Calls the setter the script bound with `script:BindSetter`, passing the arguments unchanged. |
| [SendUpdate](#sendupdate)`(...: any): ()` | Fires `ExposedUpdate` on the script, or on the instance's running behaviour, with the arguments unchanged. |
| [AddTag](#addtag)`(tag: string): ()` | Adds a tag to the instance. |
| [RemoveTag](#removetag)`(tag: string): boolean` | Removes the tag. |
| [HasTag](#hastag)`(tag: string): boolean` | Returns true if the instance has the tag. |
| [GetTags](#gettags)`(): { string }` | Returns the instance's tags in the order they were added. |
| [GetPropertyChangedSignal](#getpropertychangedsignal)`(property: string): GameBindableInput<()>` | Returns a signal that fires with no arguments when the named property changes. |
| [FindFirstChild](#findfirstchild)`(name: string, recursive: boolean?): Instance?` | Returns the first child with this name, or `nil`. |
| [FindFirstChildOfClass](#findfirstchildofclass)`(className: ClassName): Instance?` | Returns the first child whose class is exactly `className`. |
| [FindFirstChildWhichIsA](#findfirstchildwhichisa)`(className: ClassName, recursive: boolean?): Instance?` | Returns the first child for which `IsA(className)` is true. |
| [FindFirstAncestor](#findfirstancestor)`(name: string): Instance?` | Walks up the parents and returns the first one with this name, or `nil`. |
| [FindFirstAncestorOfClass](#findfirstancestorofclass)`(className: ClassName): Instance?` | Returns the closest ancestor whose class is exactly `className`. |
| [FindFirstAncestorWhichIsA](#findfirstancestorwhichisa)`(className: ClassName): Instance?` | Returns the closest ancestor for which `IsA(className)` is true. |
| [WaitForChild](#waitforchild)`(name: string, timeout: number?): Instance?` | *Yields.* Returns the child with this name. |
| [GetChildren](#getchildren)`(): { Instance }` | Returns a new array of the direct children, in the order they were added. |
| [GetDescendants](#getdescendants)`(): { Instance }` | Returns a new array of every descendant. |
| [GetPropertyNames](#getpropertynames)`(): { string }` | Returns the names of every property of this class, inherited ones included. |
| [IsA](#isa)`(className: ClassName): boolean` | Returns `true` if the instance's class is `className` or inherits from it. |
| [Implements](#implements)`(traitName: string): boolean` | Returns `true` if the instance's class, or a class it inherits from, implements the Shade Script trait `traitName`. |
| [IsAncestorOf](#isancestorof)`(descendant: Instance): boolean` | Returns `true` if `descendant` is somewhere inside this instance. |
| [IsDescendantOf](#isdescendantof)`(ancestor: Instance): boolean` | Returns `true` if this instance is somewhere inside `ancestor`. |
| [GetFullName](#getfullname)`(): string` | Returns the names from the top of the tree down to this instance, joined with dots, for example `Workspace.Car.Wheel`. |
| [Clone](#clone)`(): Instance` | Returns a deep copy of the instance with all its descendants, properties and attributes. |
| [Destroy](#destroy)`(): ()` | Removes the instance for good. |
| [ClearAllChildren](#clearallchildren)`(): ()` | Destroys every child. |

### SetAttribute

```lua
BaseInstance:SetAttribute(name: string, value: (boolean | number | string | Vector3 | Color3 | CFrame)?): ()
```

Stores a named value on the instance. Names use letters, digits and `_`, up to 100 characters. Numbers must be finite. Passing `nil` removes the attribute. Attributes are saved with the scene, copied by `Clone` and editable in Studio's Properties panel. A change fires `AttributeChanged` and the signal from `GetAttributeChangedSignal`; setting the same value again fires nothing.

```lua
local door = workspace.Door
door:SetAttribute("Locked", true)
door:SetAttribute("Code", 1234)
print(door:GetAttribute("Locked"))
```

### GetAttribute

```lua
BaseInstance:GetAttribute(name: string): (boolean | number | string | Vector3 | Color3 | CFrame)?
```

Returns the attribute's value, or `nil` if it isn't set.

### GetAttributes

```lua
BaseInstance:GetAttributes(): { [string]: boolean | number | string | Vector3 | Color3 | CFrame }
```

Returns a new table with every attribute, keyed by name.

### GetAttributeChangedSignal

```lua
BaseInstance:GetAttributeChangedSignal(name: string): GameBindableInput<()>
```

Returns a signal that fires with no arguments when this one attribute changes or is removed. An invalid attribute name raises an error.

```lua
door:GetAttributeChangedSignal("Locked"):BindAction("lockChanged", function()
	print("Locked is now", door:GetAttribute("Locked"))
end)
```

### Get

```lua
BaseInstance:Get(...: any): ...any
```

Calls the getter the script bound with `script:BindGetter`, passing the arguments unchanged, and returns its results. On an instance with a running behaviour, it calls that behaviour's getter. See [Getters and setters](../behaviours.md#getters-and-setters).

### Set

```lua
BaseInstance:Set(...: any): ...any
```

Calls the setter the script bound with `script:BindSetter`, passing the arguments unchanged. On an instance with a running behaviour, it calls that behaviour's setter.

### SendUpdate

```lua
BaseInstance:SendUpdate(...: any): ()
```

Fires `ExposedUpdate` on the script, or on the instance's running behaviour, with the arguments unchanged. Listen with `instance.ExposedUpdate:BindAction(...)`. See [Update notices](../behaviours.md#update-notices).

### AddTag

```lua
BaseInstance:AddTag(tag: string): ()
```

Adds a tag to the instance. A tag is any string of 1 to 100 bytes, spaces included. Adding a tag the instance already has does nothing. Tags are saved with the scene, copied by `Clone` and editable in the Tags section of Studio's Properties panel. Use [CollectionService](CollectionService.md) to find tagged instances and to react when they appear or go away.

```lua
local goblin = workspace.Goblin
goblin:AddTag("Enemy")
print(goblin:HasTag("Enemy"))
```

### RemoveTag

```lua
BaseInstance:RemoveTag(tag: string): boolean
```

Removes the tag. Returns false if the instance didn't have it.

### HasTag

```lua
BaseInstance:HasTag(tag: string): boolean
```

Returns true if the instance has the tag.

### GetTags

```lua
BaseInstance:GetTags(): { string }
```

Returns the instance's tags in the order they were added.

### GetPropertyChangedSignal

```lua
BaseInstance:GetPropertyChangedSignal(property: string): GameBindableInput<()>
```

Returns a signal that fires with no arguments when the named property changes. An unknown property name raises an error. On a [Camera](Camera.md), `"ViewportSize"` works too and fires when the viewport is resized.

```lua
local part = workspace.Lamp
part:GetPropertyChangedSignal("Color"):BindAction("colorWatch", function()
	print("New color", part.Color)
end)
```

### FindFirstChild

```lua
BaseInstance:FindFirstChild(name: string, recursive: boolean?): Instance?
```

Returns the first child with this name, or `nil`. With `recursive` set to `true` it searches all descendants instead. On [FileStorage](FileStorage.md) and [FileDirectory](FileDirectory.md) the non-recursive form loads the file from disk.

### FindFirstChildOfClass

```lua
BaseInstance:FindFirstChildOfClass(className: ClassName): Instance?
```

Returns the first child whose class is exactly `className`. Subclasses don't match; use `FindFirstChildWhichIsA` for that.

### FindFirstChildWhichIsA

```lua
BaseInstance:FindFirstChildWhichIsA(className: ClassName, recursive: boolean?): Instance?
```

Returns the first child for which `IsA(className)` is true. With `recursive` set to `true` it searches all descendants.

```lua
local anyPart = model:FindFirstChildWhichIsA("BasePart", true)
```

### FindFirstAncestor

```lua
BaseInstance:FindFirstAncestor(name: string): Instance?
```

Walks up the parents and returns the first one with this name, or `nil`.

### FindFirstAncestorOfClass

```lua
BaseInstance:FindFirstAncestorOfClass(className: ClassName): Instance?
```

Returns the closest ancestor whose class is exactly `className`.

### FindFirstAncestorWhichIsA

```lua
BaseInstance:FindFirstAncestorWhichIsA(className: ClassName): Instance?
```

Returns the closest ancestor for which `IsA(className)` is true.

```lua
local model = part:FindFirstAncestorWhichIsA("Model")
```

### WaitForChild

```lua
BaseInstance:WaitForChild(name: string, timeout: number?): Instance?
```

*Yields.*

Returns the child with this name. If it doesn't exist yet, the calling coroutine yields until a child with that name is added, or an existing child is renamed to it. With a `timeout` in seconds it returns `nil` when the time runs out. Without a timeout it waits forever and prints an "Infinite yield possible" warning after 5 seconds. On [FileStorage](FileStorage.md) and [FileDirectory](FileDirectory.md) it does the same as `LoadAsync`.

```lua
local dummy = workspace:WaitForChild("Dummy")
local hat = dummy:WaitForChild("Hat", 2)
if hat == nil then
	warn("No hat after 2 seconds")
end
```

### GetChildren

```lua
BaseInstance:GetChildren(): { Instance }
```

Returns a new array of the direct children, in the order they were added.

### GetDescendants

```lua
BaseInstance:GetDescendants(): { Instance }
```

Returns a new array of every descendant. Each instance comes before its own children.

```lua
for _, item in model:GetDescendants() do
	if item:IsA("BasePart") then
		item.Anchored = true
	end
end
```

### GetPropertyNames

```lua
BaseInstance:GetPropertyNames(): { string }
```

Returns the names of every property of this class, inherited ones included.

### IsA

```lua
BaseInstance:IsA(className: ClassName): boolean
```

Returns `true` if the instance's class is `className` or inherits from it. `className` is typed as `ClassName`, a union of every registered class name, so luau-lsp autocompletes it. Abstract classes such as [BasePart](BasePart.md), [GuiObject](GuiObject.md) or [Light](Light.md) are useful here; the [inheritance tree](index.md#inheritance-tree) shows which classes each one covers.

```lua
if hit:IsA("BasePart") then
	hit.Color = Color3.fromRGB(255, 0, 0)
end
```

### Implements

```lua
BaseInstance:Implements(traitName: string): boolean
```

Returns `true` if the instance's class, or a class it inherits from, implements the Shade Script trait `traitName`. See [Shade Script](../../shade-script.md).

### IsAncestorOf

```lua
BaseInstance:IsAncestorOf(descendant: Instance): boolean
```

Returns `true` if `descendant` is somewhere inside this instance.

### IsDescendantOf

```lua
BaseInstance:IsDescendantOf(ancestor: Instance): boolean
```

Returns `true` if this instance is somewhere inside `ancestor`.

### GetFullName

```lua
BaseInstance:GetFullName(): string
```

Returns the names from the top of the tree down to this instance, joined with dots, for example `Workspace.Car.Wheel`. The `game` root is left out.

### Clone

```lua
BaseInstance:Clone(): Instance
```

Returns a deep copy of the instance with all its descendants, properties and attributes. Every copy gets a new UUID. The copy has no parent. Instance references inside the copied tree are remapped to the copies: a cloned [Weld](Weld.md) points at the cloned parts, and a cloned [Model](Model.md) keeps its own `PrimaryPart`. Services and `game` can't be cloned.

```lua
local template = game:GetService("RenderedStorage"):WaitForChild("Coin")
local coin = template:Clone()
coin.Parent = workspace
```

### Destroy

```lua
BaseInstance:Destroy(): ()
```

Removes the instance for good. It fires `Destroying`, destroys every descendant, sets `Parent` to `nil` and locks it, then disconnects all of the instance's signals. Animator tracks, sound voices and other runtime state tied to it are released. When a [Script](Script.md) is destroyed, the connections it made are released too. Calling it twice does nothing. Services and `game` can't be destroyed.

### ClearAllChildren

```lua
BaseInstance:ClearAllChildren(): ()
```

Destroys every child. Services are skipped.

## Events

| Event | Handler receives | Description |
| --- | --- | --- |
| [Destroying](#destroying) | nothing | Fires when `Destroy` is called, before the descendants are destroyed. |
| [ChildAdded](#childadded) | `child: Instance` | Fires when an instance is parented directly to this one. |
| [ChildRemoved](#childremoved) | `child: Instance` | Fires when a direct child is moved somewhere else, set to `nil` or destroyed. |
| [Changed](#changed) | `property: string` | Fires with a property name each time a property changes, `Parent` and `Name` included. |
| [AttributeChanged](#attributechanged) | `name: string` | Fires with the attribute's name when an attribute is set to a new value or removed. |
| [ExposedUpdate](#exposedupdate) | `...any` | Fires with whatever was passed to `SendUpdate`. |

### Destroying

```lua
BaseInstance.Destroying: GameBindableInput<()>
```

The handler receives no arguments.

Fires when `Destroy` is called, before the descendants are destroyed.

```lua
local folder = Instance.new("Folder")
folder.Destroying:BindAction("log", function()
	print("Folder destroyed")
end)
folder.Parent = workspace
task.delay(2, function()
	folder:Destroy()
end)
```

### ChildAdded

```lua
BaseInstance.ChildAdded: GameBindableInput<Instance>
```

The handler receives `child: Instance`.

Fires when an instance is parented directly to this one.

### ChildRemoved

```lua
BaseInstance.ChildRemoved: GameBindableInput<Instance>
```

The handler receives `child: Instance`.

Fires when a direct child is moved somewhere else, set to `nil` or destroyed.

### Changed

```lua
BaseInstance.Changed: GameBindableInput<string>
```

The handler receives `property: string`.

Fires with a property name each time a property changes, `Parent` and `Name` included. A bulk update fires it once per changed property. Attributes fire `AttributeChanged` instead.

### AttributeChanged

```lua
BaseInstance.AttributeChanged: GameBindableInput<string>
```

The handler receives `name: string`.

Fires with the attribute's name when an attribute is set to a new value or removed.

### ExposedUpdate

```lua
BaseInstance.ExposedUpdate: GameBindableInput<...any>
```

The handler receives `...any`.

Fires with whatever was passed to `SendUpdate`. On a script it is the script's own signal; on an instance with a running behaviour it is that behaviour's signal. See [Update notices](../behaviours.md#update-notices).

```lua
local enemy = workspace.Enemy
enemy.ExposedUpdate:BindAction("healthBar", function(name, value)
	print(name, "is now", value)
end)
enemy:Set("Health", 40)
```

## Example

```lua
local crate = Instance.new("Part")
crate.Name = "Crate"
crate:SetAttribute("Points", 10)
crate:AddTag("Pickup")
crate.Parent = workspace

crate.Changed:BindAction("log", function(property)
	print(crate:GetFullName(), property, "changed")
end)

for _, child in workspace:GetChildren() do
	if child:IsA("BasePart") and child:HasTag("Pickup") then
		print(child.Name, child:GetAttribute("Points"))
	end
end
```

## See also

- [Instances › BaseInstance](../instance.md#baseinstance)
