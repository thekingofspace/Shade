# Shade Script

Shade Script is the `.class`, `.trait`, `.enum` and `.global` files in a project: small declaration scripts that add new entries to Shade's registries (instance classes, services, traits, enums and globals), with their behaviour programmed in Luau. A `.class` file says what a class is (its properties, methods and events); its *unit*, a `unit.luau` next to it, implements it. A `.trait` file declares members that many classes can share, a `.enum` file adds an enum, and a `.global` file adds a global name that every script can use, with its value returned by its unit.

What Shade Script adds is real: custom classes work with `Instance.new`, `IsA`, `ClassName`, `FindFirstChildOfClass`, `CollectionService`, `Changed`, saving, `Clone`, `GetService`, the generated types and Studio's Insert menu, Explorer and Properties panel like built-in classes do.

## Files

```
MyGame/
  classes/
    Container.class          the declaration
    Container/
      unit.luau              the implementation
      icon.svg               optional Studio icon
    Inventory.class
    Inventory/
      unit.luau
    Damageable.trait         a trait classes can implement
    Damageable/
      unit.luau              default methods for the trait
    Rarity.enum              a custom enum
    Settings.global          a global every script can use
    Settings/
      unit.luau              returns the global's value
    Loot/                    any folder layout works
      Gem.class
      Gem/unit.luau
```

- `classes/<Name>.class` declares the class. The file name must match the class name.
- `classes/<Name>/unit.luau` is the unit, next to the declaration in a folder named after the class.
- `classes/<Name>/icon.svg` is the icon Studio shows in the Explorer, the Insert menu and the Properties header. Classes without an icon use their parent class's icon, or a package icon.
- `classes/<Name>.trait` declares a trait, with optional default methods in `classes/<Name>/unit.luau`, see [Traits](#traits).
- `classes/<Name>.enum` declares a custom enum, see [Enums](#enums).
- `classes/<Name>.global` declares a global, with its value returned by `classes/<Name>/unit.luau`, see [Globals](#globals).
- Declarations can sit in subfolders of `classes/` (up to 8 levels deep). Class, enum and global names are still global, so two files can't declare the same name.
- Extension crates can ship their own Shade Script in `extensions/<crate>/classes/`, see [Shade Script in extensions](#shade-script-in-extensions).

## Classes

```
-- comments start with --
class Inventory
inherits Container
behaviour denied

property Capacity: number = 10
property Holder: Model?
property readonly Count: number = 0
property Opened: signal(who: string)
method AddItem(item: string, count: number?): boolean
method GetItems(): { string }
event ItemAdded(item: string, count: number)
```

Each line is one declaration. A declaration whose brackets are still open continues on the next line, so long method signatures can be split.

| Declaration | Meaning |
| --- | --- |
| `class <Name>` | Required, and must come first. Letters, digits and `_`, starting with a letter or `_`, up to 64 characters. It can't be the name of a built-in class or another custom class. |
| `inherits <Class>` | Optional. The parent must be another custom class (built-in classes such as `Folder` or `Part` are rejected). Without it the class extends `Instance`. `extends` works too. |
| `behaviour allowed` / `behaviour denied` | Optional. Whether instances can take a [Behaviour](api/behaviours.md), see [Behaviours](#behaviours). |
| `service` / `service client` / `service server` / `service shared` | Optional. Makes the class a [service](#services). |
| `service custom` / `service custom client` / `service custom server` | Optional. Makes the class a service that lives in Studio's *Custom* panel, see [Services in the Custom panel](#services-in-the-custom-panel). |
| `internal` | Optional. Only class code can create the class, see [Internal classes](#internal-classes). |
| `implements <Trait>, <Trait>` | Optional, one line. Adds the traits' members to the class, see [Traits](#traits). |
| `parents [A, B]` / `children [A, B]` / `descendants [A, B]` | Optional. Where instances may sit and what they may contain, see [Hierarchy rules](#hierarchy-rules). |
| `property [readonly] <Name>: <Type> [= <default>] [min <n>] [max <n>]` | A saved property. See the types, defaults and [ranges](#ranges) below. |
| `property <Name>: signal(<parameters>)` | A signal on every instance. Same as `event`. |
| `method <Name>(<parameters>)[: <ReturnType>]` | A method the unit implements. Leave out `self`. Without a return type it returns `()`. |
| `event <Name>(<parameters>)` | A signal on every instance. `event Name` without parameters is fine. |

Parameters and return types are written in Luau's type syntax (`item: string, count: number?`, `...: any`, `{ string }`) and are copied into the generated types. A parameter without a type is `any`.

### Property types

| Type | Default when none is given |
| --- | --- |
| `number` | `0` |
| `string` | `""` |
| `boolean` (or `bool`) | `false` |
| `Vector3`, `Vector2` | zero |
| `CFrame` | identity |
| `Color3` | black |
| `UDim`, `UDim2`, `Rect` | zero |
| `ColorSequence`, `NumberSequence` | white / `0` |
| `Enum.<Name>`, a built-in enum such as `Enum.PartShape` or a [custom enum](#enums) | the enum's first item |
| `AssetRef`, `AssetRef<Image>` (also `Mesh`, `Shader`, `Animation`, `Audio`, `SoundGraph`, `Font`, `Any`) | no asset |
| A class name: `Instance`, `BasePart`, `Inventory`, … (optionally with `?`) | `nil` |

Instance properties:

- accept the named class or a subclass of it; anything else is rejected with an error like `BasePart expected, got Folder`,
- read as `nil` once the target is destroyed,
- are saved by UUID in scene files and the binary format, and remapped by `Clone` when the target is inside the cloned tree,
- use the instance picker in Studio's Properties panel.

Only instance properties can be `nil`, so `?` on any other type is an error.

### Defaults

Defaults are literals: numbers (`10`, `-2.5`, `0x10`, `math.huge`), strings (`"text"`, `'text'`), `true`, `false`, `nil` (instance properties only), and the constructors `Vector3.new`, `Vector3.zero/one`, `Vector2.new`, `Color3.new`, `Color3.fromRGB`, `Color3.fromHSV`, `Color3.fromHex`, `CFrame.new`, `CFrame.identity`, `UDim.new`, `UDim2.new`, `UDim2.fromScale`, `UDim2.fromOffset`, `Rect.new`, `NumberSequence.new` and `ColorSequence.new` with literal arguments. Enum properties take `Enum.PartShape.Ball`, `"Ball"` or just `Ball`.

### Ranges

Number properties can have a range: `min`, `max` or both, after the type or the default.

```
property Health: number = 100 min 0 max 100
property Speed: number max 16
property Floor: number min -5
```

- Every write is clamped into the range: from scripts, from the class's own unit, from Studio's Properties panel and IPC, and when values load or migrate. `Changing` sees the value already clamped, and whatever it returns is clamped again.
- A default outside the range is an error (`property Health default 150 is outside its range (min 0 max 100)`). Without a default, the property starts at `0` clamped into the range, so `min 5` starts at 5.
- Bounds are number literals, including `math.huge` and negative numbers. `min` can't be greater than `max`.
- Only `number` properties take a range. Studio shows a slider when both bounds are set and a clamped number box when only one is.

### Read-only properties

`property readonly Count: number = 0` is saved and shown like any property, but only the class itself can change it. Plain assignment works inside the class's unit, and inside the unit of any class it inherits from:

```lua
function class.AddItem(self, item, count)
	self.Count += count or 1
end
```

Anywhere else (scripts, other classes' units, the command bar, Studio's Properties panel, IPC) the write fails with `Count is a read-only property of Inventory`. Writes from inside the class still fire `Changed` and `GetPropertyChangedSignal`.

"Inside the class" is decided like `DenyExternalEditing`: Shade walks the Lua stack to the nearest frame that belongs to a script or a unit and checks whether that unit is the instance's class or one of its ancestors.

### Internal classes

An `internal` line makes a class that only class code can create:

```
class Sword
internal
property Damage: number = 10
```

- `Instance.new("Sword")` from scripts, the command bar and plugins fails with `Sword can only be created by class code`. So do Studio's Insert menu (it doesn't list internal classes) and IPC `create`.
- Code in any class's unit can create one with `Instance.new`, so a service can hand them out (see the [example](#example-a-service-that-hands-out-internal-items)).
- `:Clone()` follows the same rule when the cloned tree contains an internal instance, so it can't be used to get around it. Studio's Duplicate still works, like loading from scenes and files.
- `internal` is inherited and a subclass can't drop it. Services are never creatable, so `internal` on a service changes nothing.

### Behaviours

`behaviour allowed` (the default) lets instances take a Behaviour like any instance. With `behaviour denied`, setting `Behaviour` fails, Studio hides the Behaviour rows in Properties and saved behaviours aren't attached. A class that doesn't say inherits its parent's setting; `behavior` is also accepted.

### Inheritance

`inherits` gives a class its parent's properties, events, methods and hooks:

- Properties and events are inherited and can't be redeclared.
- Methods resolve through the class chain at call time: the nearest unit that defines `class.<Method>` wins, so a subclass overrides a method just by defining it. `class.Super.<Method>(self, ...)` calls the parent's version.
- `Constructed` runs for every class in the chain, parent first. `Registered` runs once per class.
- `IsA` is true for every class in the chain and for `BaseInstance`.
- `behaviour` is inherited unless the subclass declares its own.
- `internal` is inherited, and a subclass can't drop it.
- `service` is not inherited: a class that inherits a service class is an ordinary class (it still `IsA` the service class). A service class can inherit any custom class.

### Names you can't use

Members can't reuse a name every Instance already has (`Name`, `Parent`, `ClassName`, `Changed`, `Destroy`, `Clone`, `FindFirstChild`, `Implements`, `Data`, `Expose`, …), and a class can't redeclare a property or event its parent declares. Methods may be redeclared in a subclass to change their signature. Methods can't be called `Registered`, `Constructed`, `Super`, `Changing`, `Changed`, `ChildAdded`, `ChildRemoved`, `AncestryChanged`, `AttributeChanged`, `Destroying`, `TagAdded` or `TagRemoved`, because those are fields of the class table. A class and its ancestors can have up to 256 properties in total.

### Hierarchy rules

Three lines limit where instances of a class can go and what they can hold. Each takes a list of class or trait names in brackets:

```
class Vault
children [Coin, Folder]
descendants [Valuable, Folder]

class Coin
implements Valuable
parents [Vault, Model]
```

| Line | Rule |
| --- | --- |
| `parents [A, B]` | Instances may only be parented to an `A` or a `B`. |
| `children [A, B]` | Only an `A` or a `B` may be a direct child. |
| `descendants [A, B]` | Everything anywhere below the instance must be an `A` or a `B`. |

- Names can be built-in classes (a subclass counts, so `BasePart` allows every part), custom classes, traits, or `Instance` for anything.
- A class keeps its parent class's rules and adds its own, so both lists must allow a move. In the example, a `class Purse inherits Vault` with `children [Coin]` only accepts coins.
- Every move is checked, from scripts (`Parent`, `Instance.new(class, parent)`) and from Studio. `descendants` checks the whole subtree being moved under any ancestor with the rule. A move that breaks a rule fails like other locked parents: `Coin can only be parented to Vault or Model`, `Vault only accepts Coin and Folder children`, `Vault only accepts Valuable and Folder descendants, not Part`.
- Loading never fails: an instance that breaks a rule in a scene or model file still loads, and a warning in the Output names it, so no data is lost.
- In Studio, the Insert menu greys out classes that the selected instance doesn't accept (hover for the reason), and a refused drag in the Explorer shows the reason in the status bar and the Output.
- Services can have rules too, for example a service with `children [Coin]`.

## Services

A `service` line turns a class into a service: an instance that exists once per game tree and that scripts reach with `game:GetService`.

```
class Armory
service client
property Stock: number = 3
method Issue(name: string): Sword
```

| Line | Scope | Where the service exists |
| --- | --- | --- |
| `service` or `service both` | Both | In every scene (saved in the scene file) and in the server tree (saved in `server.shadeserver`), as two separate instances. |
| `service client` | Client | In every scene, saved in the scene file. Not on the server. |
| `service server` | Server | In the server tree only, saved in `server.shadeserver`. |
| `service shared` | Shared | Once, in the shared tree (`shared.shadeshared`, next to GameModuleService). Each play session copies it into both the client game and the server game, so edits in Studio are made once for both. |

- The service is created by default: every tree in its scope gets one when it loads or is created, including scenes saved before the service existed. In Studio, adding a `service` line adds it to the open scene, shared and server trees right away.
- `game:GetService("Armory")` and `game:FindService("Armory")` return that one instance. Repeated calls never create anything: within a runtime they return the same Luau value (`rawequal` and `==` are true, and it works as a table key), and its unit's `Constructed` runs once per runtime, at startup before scripts.
- `Instance.new("Armory")` fails with `Armory is a service; get it with game:GetService("Armory") instead of creating one`. Services can't be cloned, reparented or destroyed.
- Apart from that it is an ordinary custom instance: properties, read-only properties, methods, events, hooks, children and `self.Data` all work, and its property values and children are saved with its tree.
- If a class stops being a service, existing instances stay where they are as ordinary instances, with a warning. If its scope changes, Studio warns: trees outside the new scope drop the service the next time they load, so move anything you need first.

### Services in the Custom panel

`service custom` gives a service its own home: one instance in the project's Custom tree, shown under **Custom** in Studio's Explorer, next to the scene, Shared and Server. You put instances inside it in Studio (folders, models, parts, ModuleScripts, configuration values, anything), they are saved with it, and every game that reaches it gets the service with all of those children. It is the place for a project-wide system that carries its own data, such as a `Players` service with team folders and templates.

| Line | Reaches | Where the copies go |
| --- | --- | --- |
| `service custom` or `service custom both` | Clients and the server | Every scene's game (and the LoadingService runtime) and the server game each get a copy. |
| `service custom client` | Clients only | Every scene's game and the LoadingService runtime. Not the server. |
| `service custom server` | The server only | The server game. Not clients. |

- **One instance, saved once.** The service and its children are saved in `custom.shadecustom` at the project root (JSON, like `shared.shadeshared`; the file is created the first time there is something to save). Like the other trees it keeps UUIDs and child order, so saving an unchanged tree writes the same bytes.
- **Live, in-memory instances.** The Custom tree is loaded with the project and kept in memory; it is not like [FileStorage](api/classes/FileStorage.md), which reads disk on every access. When a game starts (Play, a scene switch, the player or server), the service is copied into it with all its children, and those copies stay loaded for the scene's lifetime. They are ordinary live instances: properties, `Changed` and property signals, attributes, tags, `FindFirstChild`, `GetChildren`, `WaitForChild`, `Clone` and the class's own unit all work, and reading a child never touches the disk.
- **Fresh copies.** Each scene gets a fresh copy from the Custom tree, like shared services, so changes a script makes during play last until the next scene switch (keep data that must survive a switch in [MemoryService](api/classes/MemoryService.md)). Client and server copies are separate instances that are not replicated.
- **A container, not a world.** Like GameStorage, nothing inside a Custom service renders, simulates, plays or animates, and Behaviours don't run there: parts don't draw or collide, Sounds and VideoFrames don't play, Animators and TerrainGenerators don't step. Clone or move things into Workspace, GameUI or SoundService to bring them to life.
- **Scripts inside.** ModuleScripts can be required (`require(game:GetService("Players").Roster)`). Scripts don't start on their own: only GameScriptService and ServerScriptService start Scripts, so put the code that drives the service in its unit or in those services. Their files live under `scripts/Custom/<Service>/`; a SyncFolder inside the service syncs its own `DefaultPath` folder. Client copies drop ServerScripts and SpawnableScripts, as everywhere else.
- **The service itself.** It can't be renamed, deleted, cloned or reparented by hand: it exists because its class does. Delete or change the `.class` file instead.

**Removing and changing the class.** Deleting the `.class` file while Studio is open removes the service and all its children from the Custom tree in one undo step (Ctrl+Z restores them; script files go to `.shade/trash` and come back with undo). Anything else keeps them: a changed `.class` file, a `.class` file with an error, or a move to another folder migrate the instance in place with its children and values, and switching between `service custom`, `service custom client` and `service custom server` only changes which games get it. If the class stops saying `service custom`, its instance and children stay in the Custom panel, are still saved, and the Output warns that games no longer get them, so move what you need. If an existing `service`/`service shared`/... class becomes `service custom`, Studio moves the open copy with the most content (and its children) into the Custom panel in one undo step and drops the other open copies.

**Types.** Custom-panel services are in `ServiceMap` like every service, so `game:GetService("Players")` is typed `Players`, and `sourcemap.json` includes the Custom tree, so luau-lsp resolves `require(game:GetService("Players").Roster)`.

#### Example: a Players service

`classes/Players.class`:

```
class Players
service custom
property MaxPlayers: number = 8 min 1
method SpawnFor(name: string): Model?
method TeamOf(name: string): string
```

`classes/Players/unit.luau`:

```lua
local class: PlayersClass = class :: any

function class.Constructed(self: Players)
	self.Data.Colors = {}
	local teams = self:FindFirstChild("Teams")
	for _, team in if teams then teams:GetChildren() else {} do
		self.Data.Colors[team.Name] = team:GetAttribute("Color")
	end
end

function class.TeamOf(self: Players, name: string): string
	local roster = self:FindFirstChild("Roster")
	local names = if roster then require(roster) else {}
	return names[name] or "Spectators"
end

function class.SpawnFor(self: Players, name: string): Model?
	local template = self:FindFirstChild("Template")
	if template == nil then
		return nil
	end
	local character = template:Clone()
	character.Name = name
	character.Parent = workspace
	return character
end
```

In Studio, the Explorer shows **Custom > Players**. Insert a Folder named `Teams` with two Folders (`Red`, `Blue`) that each have a `Color` attribute, a Model named `Template`, and a ModuleScript named `Roster` (its file is `scripts/Custom/Players/Roster.luau`):

```lua
return { ada = "Red", grace = "Blue" }
```

A Script in GameScriptService can then use it:

```lua
local Players = game:GetService("Players")
print(Players.MaxPlayers, #Players.Teams:GetChildren(), Players:TeamOf("ada"), Players.Data.Colors.Red)
local ada = Players:SpawnFor("ada")
print(ada.Parent == workspace, Players.Template.Parent == Players)
```

It prints `8 2 Red` and the Red team's colour, then `true true`: the template stays in the service, and its clone joins the world in Workspace. Server scripts get their own copy of the service (it says `service custom`, which reaches both) and can use `TeamOf` and the folders the same way.

## Traits

A trait is a set of members that many classes can share. It lives in `classes/<Name>.trait`:

```
-- classes/Damageable.trait
trait Damageable
requires Living
property readonly Health: number = 100 min 0 max 100
method TakeDamage(amount: number): number
method Heal(amount: number)
event Damaged(amount: number)
```

- The first line is `trait <Name>`, and the name must match the file name. Traits and classes share names, so a trait can't be named like a class.
- `requires A, B` (one line, also spelled `inherits`) pulls other traits in: whoever implements `Damageable` also gets `Living`.
- The members use the same `property`, `method` and `event` lines as a `.class` file, including `readonly` and ranges. Traits can't have `inherits` (of a class), `behaviour`, `service`, `internal` or hierarchy rules.

A class picks traits up with one `implements` line:

```
class Golem
implements Damageable, Burnable
property Speed: number = 4 min 0 max 10
```

- The traits' properties, methods and events become members of the class. In Studio's Properties panel each trait's properties are grouped under the trait's name.
- A name may only come from one place. Two traits declaring the same member, or a trait member that the class or one of its parent classes also declares, is an error that names both. A trait the parent class already implements isn't added again.
- `instance:IsA("Damageable")` is true for every implementor (traits count as classes for `IsA`, `FindFirstChildWhichIsA` and `FindFirstAncestorWhichIsA`), and `instance:Implements("Damageable")` is true only for traits. Properties can be typed with a trait (`property Target: Damageable?`), and [hierarchy rules](#hierarchy-rules) can name traits.

### Trait units

`classes/<Name>/unit.luau` next to the trait gives it default methods, written against a `trait` global (a table with `Name` and `Data`, one per trait per runtime):

```lua
function trait.TakeDamage(self, amount)
	self.Health -= amount
	self.Damaged:Fire(amount)
	return self.Health
end
```

- A method call looks in the class's unit first, then its parent classes' units, then the trait units, and fails with an error naming the trait and both units if none defines it. So a class overrides a trait method just by defining it.
- `trait.Constructed(self)` runs for every implementor before the classes' own `Constructed`, `trait.Registered()` runs once per runtime, and hooks (`trait.Changed`, …) work like class hooks; a class hook of the same name wins.
- Trait units count as the class's own code for its read-only properties, so `self.Health -= amount` above works while scripts get `Health is a read-only property of Golem`.

## Enums

`classes/<Name>.enum` adds an enum that scripts use as `Enum.<Name>` and declarations use as a property, parameter or return type:

```
-- classes/Rarity.enum
enum Rarity
Common
Rare = 5
Epic
Legendary = 10
```

- The first line is `enum <Name>`, and the name must match the file name. It can't be the name of a built-in enum or another custom enum.
- Each following line is an item: `Name` or `Name = <value>`. Values are whole numbers from 0 to 4294967295 (decimal, or hex like `0x10`). An item without a value takes the previous item's value plus one, starting at 0, so above `Epic` is 6.
- Item names and values must be unique. `GetEnumItems`, `FromName` and `FromValue` can't be item names.
- `--` starts a comment. Errors show in the Output as `classes/Rarity.enum:4: ...` like class errors.

Custom enum items work like built-in ones: `Enum.Rarity.Epic.Name`, `.Value`, `.EnumType`, `tostring`, `typeof(item) == "EnumItem"`, `==`, `item:IsA("Rarity")`, use as table keys (items are interned per runtime), `Enum.Rarity:GetEnumItems()`, `Enum:GetEnums()`, and they cross the network like built-in items. Every enum, built-in or custom, also has `Enum.X:FromName(name)` and `Enum.X:FromValue(value)`, which return the item or `nil`.

In a declaration:

```
class Loot
property Tier: Enum.Rarity = Rare
method Roll(): Enum.Rarity
event Rolled(tier: Enum.Rarity)
```

The default can be the bare item name (`Rare`), `Enum.Rarity.Rare` or `"Rare"`, and without one the property starts at the first item. Assigning an item of another enum, a name that isn't an item or a value no item has fails (`Enum.Rarity expected, got Enum.PartShape.Ball`, `Mythic is not a valid member of Enum.Rarity`). Assigning `"Epic"` or `6` converts to the item. Studio's Properties panel edits enum properties with a dropdown.

Enum properties are saved by item name. When an enum changes:

- items that still exist keep their value, even if their number changed;
- an instance whose item was removed falls back to the property's default, with a warning in the Output;
- if the enum is deleted, classes that use it fail to load with an error and their instances keep their saved values (in the file, as placeholders) until the enum is back.

`types.d.luau` declares each custom enum like a built-in one (`EnumRarity`, `Enum.Rarity.Epic`), so luau-lsp checks enum property assignments.

## Globals

A `.global` file adds a global name that every script, module and unit can use, with a Luau type for autocomplete. Its unit returns the value. Globals are handy for things code reaches for all the time, the way it uses `game`:

`classes/Players.global`:

```
global Players: PlayerService
```

`classes/Players/unit.luau`:

```lua
return game:GetService("PlayerService")
```

From then on, any script can write `Players:GetPlayers()` instead of `game:GetService("PlayerService"):GetPlayers()`.

A global can hold any value: a service, a table of settings and functions, a custom class instance. A type that is too long for one line can wrap inside its brackets:

`classes/Settings.global`:

```
-- game-wide settings
global Settings: {
	Volume: number,
	Muted: boolean,
	SetVolume: (volume: number) -> (),
}
```

`classes/Settings/unit.luau`:

```lua
local Settings = { Volume = 1, Muted = false }

function Settings.SetVolume(volume: number)
	Settings.Volume = math.clamp(volume, 0, 1)
end

return Settings
```

The rules:

- A `.global` file has one `global <Name>: <Type>` line and, optionally, a [`deferred`](#deferred-globals) line. Leave out `: <Type>` for `any`. The file name must match the name, and the unit is `<Name>/unit.luau` next to it, like a class unit.
- The unit returns exactly one value, like a ModuleScript (`return nil` is allowed). Its value is used as it is; a table stays the same table, so writes like `Settings.Volume = 0.5` are seen by every script.
- The name can't be an engine global (`game`, `workspace`, `script`, `plugin`, `shared`, `require`, `Instance`, `Enum`, `task`, `print`, `math`, `Vector3`, `MemoryService`, `Globals`, …, or anything the engine or an extension declares), can't be the name of a class or trait (they would share the `<Name>/` folder), and can only be declared once across the project and its extensions.
- The type can use Luau's built-in types, class and trait names, enum types (`EnumMaterial`, not `Enum.Material`) and any type in `types.d.luau`, in table, function, union and optional types. Unknown names and `typeof(...)` are errors, because one bad type would stop luau-lsp from loading `types.d.luau` at all.

`types.d.luau` gets a `declare` line for each global, so luau-lsp types and autocompletes it:

```luau
declare Players: PlayerService
declare Settings: { Volume: number, Muted: boolean, SetVolume: (volume: number) -> (), }
```

### When globals are set up

Each runtime has its own globals, set up when it starts, before any of its scripts run. The order is:

1. Trait and class units run (their top-level code, then `Registered`).
2. Global units run, one at a time. A unit that mentions another global's name runs after that global; if two units mention each other, they run in name order and the Output warns.
3. `Constructed` runs for the custom instances already in the game.
4. Scripts start.

So a global can use custom classes (create instances, call their methods), and classes can use globals in `Constructed`, methods and hooks. Only a class unit's top-level code and `Registered` run before the globals exist; read globals inside functions there.

Setup can yield, for example while a `require` waits for a module to load from disk, or in `task.wait` or `WaitForChild`. Scripts wait until setup is done. If it is still running after 10 seconds, the Output names what is still running and scripts start anyway; a global that is still being set up gets its value when its unit returns. Start endless loops with `task.spawn` instead of running them in a unit's top level, `Registered` or a global unit.

If a global's unit errors, or doesn't return exactly one value, the Output shows

```
Global Settings failed to set up, so it is nil: classes/Settings/unit.luau:4: attempt to index nil with 'Volume'
```

with a clickable location, the global stays `nil`, and scripts still start.

Global units run in every runtime, including Studio's command bar and plugins, so in edit mode too. Like `Constructed`, they shouldn't change the scene.

### Deferred globals

A `deferred` line keeps the unit from running at setup:

`classes/Boss.global`:

```
global Boss: BossController
deferred
```

`Boss` is `nil` and `Globals.Has("Boss")` is `false` until a script calls `Globals.Init("Boss")`. That call runs the unit right then, so whatever the unit does happens at that point of the game, sets the global and returns its value. If the unit yields, `Globals.Init` waits for it. Later calls return the same value without running the unit again, from any script. If the unit errors, `Globals.Init` raises the error (`Global Boss failed to set up, so it is nil: …`), the global stays `nil` and a later `Globals.Init` tries again.

```lua
local boss = Globals.Init("Boss")
print(boss == Boss)
```

### Declaring globals while the game runs

`Globals.Declare(name, value)` makes a global from Luau, visible to every script, module and unit of that runtime from then on, including code that is already running:

```lua
Globals.Declare("RoundNumber", 1)

task.delay(5, function()
	print(RoundNumber)
end)
```

Calling `Globals.Declare` again with the same name replaces the value, and `Globals.Remove(name)` removes it. Declared globals have no type, so luau-lsp reports their names as unknown globals; give the global a `.global` file with a `deferred` line instead when you want it typed. `Globals.Declare` errors for invalid names, engine globals, names of `.global` files, other existing globals and `nil` values. It only makes values: classes can't be made from Luau (see [below](#classes-and-globals-across-scenes)).

### The Globals library

| Member | Meaning |
| --- | --- |
| `Globals.Init(name)` | Sets up a `.global` file's global that isn't set yet (a deferred one, or one whose setup failed) and returns its value. Returns the value right away when it is already set. Yields while the unit yields. |
| `Globals.Declare(name, value)` | Declares or replaces a global made from Luau. |
| `Globals.Remove(name)` | Removes a global made with `Globals.Declare`; returns whether there was one. `.global` files' globals can't be removed. |
| `Globals.Has(name)` | Whether the custom global is set. |
| `Globals.Get(name)` | The custom global's value, or `nil`. |
| `Globals.GetNames()` | The names of the custom globals that are set, sorted. |
| `Globals.Declared` | A [signal](api/signals.md) fired with the name whenever a custom global is set: at setup, by `Globals.Init`, by `Globals.Declare` and when a reload re-runs a unit. |

`Globals.Declared` lets code wait for a global that another script declares:

```lua
while not Globals.Has("Arena") do
	Globals.Declared:Wait()
end
```

## Units

The unit is the Luau side of a class: a Luau file that runs with a `class` global: a table for that class.

| Field | Meaning |
| --- | --- |
| `class.Name` | The class name. |
| `class.Data` | A table for the class itself, one per class per runtime. |
| `class.Super` | The parent class's table, or `nil`. |
| `function class.Registered()` | Runs once when the class is registered in a runtime, after the unit's top-level code. Parents register before children. |
| `function class.Constructed(self)` | Runs once per instance per runtime. See below. |
| `function class.<Method>(self, ...)` | Implements a declared method. |
| `function class.<Hook>(self, ...)` | Optional hooks, see below. |

Every instance also has `self.Data`, a table of its own in each runtime. It isn't saved and starts empty in every runtime. Declared events are signals on each instance: `self.ItemAdded:Fire(item, count)` in the unit, `bag.ItemAdded:BindAction("log", ...)` in scripts, with `Once`, `Wait`, `UnbindAction` like every [signal](api/signals.md).

```lua
function class.Registered()
	class.Data.Created = 0
end

function class.Constructed(self)
	class.Data.Created += 1
	self.Data.Items = {}
end

function class.AddItem(self, item, count)
	count = count or 1
	if self.Count + count > self.Capacity then
		return false
	end
	table.insert(self.Data.Items, item)
	self.Count += count
	self.ItemAdded:Fire(item, count)
	return true
end
```

Calling a method that the declaration doesn't list fails like any unknown member (`Foo is not a valid member of Inventory`), and Studio warns about functions in the unit that the declaration doesn't list. Calling a declared method that no unit in the chain implements fails with a message naming the declaration and the unit.

### When units run

Units run first in every runtime: the game client, the server, Studio's command bar, Studio plugins and the loading runtime. When a runtime starts, Shade runs each trait's and class's unit and `Registered` (parents before children), then sets up the [globals](#when-globals-are-set-up), then constructs every custom instance already in that runtime's game, and only then starts scripts. If a unit yields, for example in a `require` of a module that is still loading, scripts wait for it (up to 10 seconds, see [When globals are set up](#when-globals-are-set-up)). Units can [require modules](#using-modules-from-units).

`Constructed` runs once per instance per runtime, before that runtime's code can use the instance:

- at runtime start for instances already in the game (including ones loaded from the scene),
- right away for `Instance.new` (before the parent is set) and for every custom instance in the result of `:Clone()`,
- otherwise the first time code in that runtime touches the instance (reads or writes a member), for example after `FileStorage:LoadAsync` or for instances another runtime created.

`Constructed` runs on its own thread like `task.spawn`, so if it yields the caller continues. In a subclass, every class in the chain gets its `Constructed` call, parent first, so a subclass doesn't need to call its parent's.

Because Studio's command bar and plugins are runtimes too, `Constructed` also runs for edit-mode instances there. Keep it to setting up `self.Data` and connections; changing saved properties in `Constructed` marks the scene as changed in Studio.

### Hooks

Hooks let the class react when code outside it changes an instance. They are optional, inherited like methods, and a subclass can override them (call `class.Super.Changed(self, ...)` to keep the parent's behaviour).

| Hook | When |
| --- | --- |
| `class.Changing(self, property, value)` | Before a write from outside the class, synchronously in the writer's thread. Return a replacement value to store, return nothing to keep `value`, or `error(...)` to reject the write (the writer gets the error). |
| `class.Changed(self, property, value, old)` | After any property of the instance changes, built-in ones (`Name`, `Parent`, …) included, from anywhere, the class's own writes included. |
| `class.ChildAdded(self, child)`, `class.ChildRemoved(self, child)` | A child was added or removed. |
| `class.AncestryChanged(self, child, parent)` | The instance or one of its ancestors (`child`) moved to `parent`. |
| `class.AttributeChanged(self, name, value)` | An attribute changed. |
| `class.TagAdded(self, tag)`, `class.TagRemoved(self, tag)` | A tag was added or removed. |
| `class.Destroying(self)` | The instance is being destroyed. |

Every hook except `Changing` runs like a signal handler: on a new thread through the scheduler, after the change. They run in every runtime that has the class's unit and has constructed the instance.

`Changing` runs only for writes made by Luau in the same runtime (`instance.Prop = value` and `game:BulkUpdate`) from outside the class. It doesn't run for the class's own writes, for writes from Studio's Properties panel, IPC or Rust, or for writes from another runtime. It must not yield. `Changed` still runs for all of them.

## Using modules from units

Class, trait and global units `require` ModuleScripts the way scripts do:

```lua
local Damage = require(game.GameModuleService.Combat.Damage)
local Util = require("Util")
local Loot = require("Combat/Loot")
```

- By instance: any ModuleScript in the runtime's game, for example in GameModuleService (the shared tree, in every scene and the server), the scene or the server tree.
- By path: a string is a path below GameModuleService, separated by `/` or `.`.
- Units aren't instances, so they have no `script` and can't require relative to themselves (`script.Parent`). Keep the modules they use in GameModuleService.
- Requires made during setup go into the runtime's module cache, the same one scripts use. A module required by a global's unit, a class unit and then a script runs once in that runtime, and all of them get the same value. Setup waits for modules that are still loading from disk, so scripts never see a class whose unit hasn't finished.
- Modules can read globals. A module loaded during setup sees the globals set up before it while it loads, so read globals inside the module's functions when they may come later.
- Compiled games ship units and modules as bytecode, and require works the same there.

## Classes and globals across scenes

Every scene has its own runtime, so a scene change starts Shade Script over:

- Custom globals are cleared, both `.global` files' globals and the ones made with `Globals.Declare`. The new scene sets up its `.global` files again from scratch (deferred ones wait for `Globals.Init` again).
- Class and trait state is rebuilt: units run again, `Registered` runs again, and `class.Data` and every `self.Data` start empty.
- The setup runs first in the new scene, before its scripts, and its requires go into the new scene's module cache, so modules run once per scene.

Use [MemoryService](api/classes/MemoryService.md) to carry data from one scene to the next.

Runtimes that don't change scenes keep their globals and class state and never run setup again: the loading runtime (LoadingService scripts) sets up once at boot, and the server's runtime lasts for the whole server session (each [server thread](server-threads.md) has its own runtime and its own globals). In Studio, every Play starts with fresh runtimes.

| | Classes and traits | Globals |
| --- | --- | --- |
| Made by | `.class` and `.trait` files only | `.global` files, or `Globals.Declare` while the game runs |
| Set up | when the runtime starts, first | when the runtime starts, after classes; deferred ones at `Globals.Init`; declared ones at `Globals.Declare` |
| Typed for luau-lsp | yes | `.global` files yes, `Globals.Declare` no |
| On a scene change | rebuilt in the new scene | cleared; `.global` files set up again |

Classes can only be made with `.class` and `.trait` files, never from Luau: no API defines or registers a class while the game runs. Their setup runs first in every runtime so their units can load and cache the modules they use before any script runs, and every script then sees complete classes. A class made halfway through a scene couldn't promise that.

## Errors

Problems are reported in Studio's Output (and the player's and server's log) as `file:line: message`, and clicking the location opens the file:

```
classes/Inventory.class:7: property Weight default: number expected, got string
classes/Inventory.class:2: Inventory can only inherit another custom class; Folder is built in
classes/Container.class:2: inheritance cycle: Container -> Crate -> Container
classes/Container/unit.luau:30: Expected identifier when parsing expression, got 'end'
classes/Inventory.class:9: Inventory declares GetItems, but classes/Inventory/unit.luau doesn't define function class.GetItems(self, ...)
classes/Settings.global:1: task is already an engine global; pick another name
classes/Settings.global:2: global Settings: unknown type Volum; use built-in types, class names or types from types.d.luau (an unknown type would stop types.d.luau from loading)
```

A class with errors is not registered. A class whose unit fails to compile is registered without its unit, so its methods error when called. A global with errors in its `.global` file is not declared; a global whose unit fails to compile is declared, typed, and stays `nil`.

## Saving, loading and reloading

Custom properties are saved like built-in ones in scene files, the binary format, FileStorage models and `.ssmf` exports. Read-only properties are saved too.

- **Deleting a class.** When a `.class` file is deleted while Studio is open, Studio removes the instances of that class from the open scene, shared, server and Custom trees in one undo step (Ctrl+Z restores them) and writes how many it removed to the Output. For a `service custom` class that includes the service and all its children. Classes that `inherits` the deleted one are flagged in the Output; their instances stay as placeholders until the `inherits` line is fixed. A `.class` file with an error, or one moved to another folder under `classes/`, is not treated as deleted.
- **Unknown classes.** If a scene contains a class that isn't defined (the `.class` file was deleted while the scene was closed, renamed, or has an error), its instances load as placeholders that keep their class name, properties and children, save them back unchanged, and can't be created with `Instance.new`. When the class appears, they become real instances of it.
- **Reloading in Studio.** Studio rescans `classes/` and `extensions/*/classes/` every 1.5 s outside Play and reloads changed declarations and units. Instances keep their values: new properties get their defaults, values that still fit a changed type are converted (for example `number` to `string`), and values that don't fit fall back to the default with a warning naming the property. Values of removed properties are kept and saved, so putting the property back restores them.
- **Units in running runtimes.** When a unit changes, plugins and the command bar re-run it: function fields are replaced, `class.Data` and every `self.Data` are kept, and `Registered` runs again. Existing instances are not constructed again. A changed global's unit runs again and replaces the value (a deferred one goes back to `nil` until the next `Globals.Init`), and a deleted `.global` file's global is removed.

## Types and autocomplete

[`types.d.luau`](types.md) gets a declaration for every custom class, its name in the `ClassName` union and in `Instance.new`'s list:

```luau
declare extern type Inventory extends Container with
	Capacity: number
	Holder: Model?
	read Count: number
	ItemAdded: GameBindableInput<string, number>
	function AddItem(self, item: string, count: number?): boolean
	function GetItems(self): { string }
end
```

Read-only properties are declared with `read`. Custom services are in `ServiceMap`, so `game:GetService("Armory")` is typed `Armory`, and custom enums are declared like built-in ones. Studio's `sourcemap.json` uses the custom class names, so luau-lsp types `workspace.Backpack` as `Inventory`.

In every unit, `class` is typed as `ShadeClass`, the defaults every class has: `Name`, `Data`, `Super`, `Registered`, `Constructed`, and the hooks with their parameters (`Changing(self, property: string, value: any)`, `ChildAdded(self, child: Instance)` and so on). Your own methods can be added to it freely.

For full typing, bind `class` to the class's own type. The file has an `<Name>Class` type for each class, with `self` typed as the class and the declared methods included, and units made with **New Class** start with this line:

```lua
local class: InventoryClass = class :: any
```

With it, `function class.Constructed(self: Inventory)` and `class.AddItem(...)` are checked against the `.class` declaration.

Each trait becomes a type made of `Instance` and the trait's members (including required traits), usable in annotations, and its implementors' declarations include the trait members:

```luau
export type Damageable = BaseInstance & {
	Health: number,
	Damaged: GameBindableInput<number>,
	TakeDamage: (self: any, amount: number) -> number,
}
```

Trait names are also in `ClassName`, so `IsA("Damageable")` autocompletes. Each [global](#globals) gets a `declare <Name>: <Type>` line. In trait units, `trait` is typed `ShadeTrait`; trait units made with **New Trait** start with `local trait: DamageableTrait = trait :: any` for full typing. Ranges and hierarchy rules aren't part of the types; they are checked when the game runs.

## Studio

- **Insert** lists custom classes under *Custom* (services and internal classes are left out, and classes the selected instance's [hierarchy rules](#hierarchy-rules) refuse are greyed out). **Project > New Class…** / **New Trait…** / **New Enum…** / **New Global…**, or **+ New Class** / **+ New Trait** / **+ New Enum** / **+ New Global** in the Assets panel's *Shade Script* section, create a template and open it.
- **Explorer** and the **Properties** header draw a class's `icon.svg`; classes without one use their parent's icon, or a package icon. Custom services are listed among the services of their tree, and `service custom` services under **Custom** (see [Services in the Custom panel](#services-in-the-custom-panel)).
- **Properties** groups custom properties under their class (trait properties under the trait), shows read-only ones greyed out, uses the instance picker for instance properties, a dropdown for enums and a slider for numbers with both bounds, and records edits for undo.
- **Live reload.** Outside Play, Studio rescans the Shade Script files every 1.5 s and reloads what changed (see [reloading](#saving-loading-and-reloading)), rewrites `types.d.luau` and redraws icons.
- **Errors** appear in the Output with their `file:line`; click the location to open the file.

## Shade Script in extensions

A [Rust extension](extensions.md) crate in `extensions/<crate>/` can ship Shade Script next to its Rust code:

```
extensions/radar/
  Cargo.toml
  src/lib.rs                 Rust: a RadarService with fast native methods
  icons/RadarService.svg     icon for the Rust class
  classes/
    Blip.class               Shade Script shipped with the crate
    Blip/unit.luau
    Blip/icon.svg
```

- `extensions/<crate>/classes/**` works exactly like the project's `classes/`: the files load, hot-reload, get types and icons, and are packed into game and server builds with the project's own classes.
- Names are global. If two crates, or a crate and the project, declare the same class, enum or global, the second one fails to load with an error naming both files, so clashes never pass silently. Prefix names with the extension's name when that helps (`RadarBlip`).
- Units can use the Rust side like any script, for example `game:GetService("RadarService")` inside `class.Constructed`, so Rust can do the heavy lifting while Luau classes shape the game-facing API.
- Rust classes declare their Studio icons with `ShadeExtension::icons()`, see [class icons](extensions.md#class-icons).

[Example: Steam extension](steam-extension.md) shows a crate with a Rust service, a Rust class with an icon and a Shade Script class that builds on them.

## Compiled games

Compile packs every `.class`, `.trait`, `.enum` and `.global` file and every unit (as bytecode) from `classes/` and `extensions/*/classes/` into both the game's and the server's game data. Icons and any other files there are not packed. Packed games load their classes and globals before the shared tree and the first scene.

`custom.shadecustom` is packed in the binary format into each build that a `service custom` service reaches, holding only the services that build gets (the game's copy without ServerScripts and SpawnableScripts), together with the `scripts/Custom/<Service>/` files of those services.

## Example: a service that hands out internal items

`classes/Sword.class`:

```
class Sword
internal
property Damage: number = 10
property readonly Owner: string = ""
method Claim(owner: string)
```

`classes/Sword/unit.luau`:

```lua
function class.Claim(self, owner)
	self.Owner = owner
end
```

`classes/Armory.class`:

```
class Armory
service client
property Stock: number = 3
method Issue(name: string): Sword?
```

`classes/Armory/unit.luau`:

```lua
function class.Issue(self, name)
	if self.Stock <= 0 then
		return nil
	end
	self.Stock -= 1
	local sword = Instance.new("Sword")
	sword.Name = `{name}'s sword`
	sword:Claim(name)
	return sword
end
```

A script using it:

```lua
local armory = game:GetService("Armory")
print(armory == game:GetService("Armory"))

local sword = armory:Issue("ada")
print(sword.Name, sword.Owner, sword.Damage, armory.Stock)

print(pcall(function()
	return Instance.new("Sword")
end))
print(pcall(function()
	return Instance.new("Armory")
end))
```

It prints `true`, `ada's sword ada 10 2`, then `false … Sword can only be created by class code` and `false … Armory is a service; get it with game:GetService("Armory") instead of creating one`. `Instance.new("Sword")` works inside the Armory unit because any class's unit may create internal classes. `Sword.Owner` is read-only, and only Sword's own unit (or a parent class's) can write it, so the Armory asks the sword to set it through `Claim`.

## Full example

A container whose position snaps to whole studs and drags its handle part along, and an inventory built on it.

`classes/Container.class`:

```
class Container
behaviour allowed

property Label: string = "box"
property readonly Opened: boolean = false
property Position: Vector3
property Handle: BasePart?
method Open(): string
event OpenedBy(who: string)
```

`classes/Container/unit.luau`:

```lua
function class.Registered()
	class.Data.Count = 0
end

function class.Constructed(self)
	class.Data.Count += 1
end

function class.Open(self)
	self.Opened = true
	self.OpenedBy:Fire(self.Label)
	return `{self.Label} is open`
end

function class.Changing(self, property, value)
	if property == "Position" then
		return Vector3.new(math.round(value.X), math.round(value.Y), math.round(value.Z))
	end
	return value
end

function class.Changed(self, property, value)
	if property == "Position" and self.Handle then
		self.Handle.Position = value
	end
end
```

`classes/Inventory.class`:

```
class Inventory
inherits Container
behaviour denied

property Capacity: number = 10
property readonly Count: number = 0
method AddItem(item: string, count: number?): boolean
method GetItems(): { string }
event ItemAdded(item: string, count: number)
```

`classes/Inventory/unit.luau`:

```lua
function class.Constructed(self)
	self.Data.Items = {}
end

function class.AddItem(self, item, count)
	local amount = count or 1
	if self.Count + amount > self.Capacity then
		return false
	end
	for _ = 1, amount do
		table.insert(self.Data.Items, item)
	end
	self.Count += amount
	self.ItemAdded:Fire(item, amount)
	return true
end

function class.GetItems(self)
	return table.clone(self.Data.Items)
end

function class.Changing(self, property, value)
	if property == "Capacity" then
		return math.clamp(value, 0, 100)
	end
	return class.Super.Changing(self, property, value)
end
```

A script using it:

```lua
local bag = Instance.new("Inventory")
bag.Name = "Backpack"
local grip = Instance.new("Part")
grip.Name = "Grip"
grip.Anchored = true
grip.Parent = bag
bag.Handle = grip
bag.Parent = workspace

bag.ItemAdded:BindAction("log", function(item, count)
	print("added", item, count)
end)

print(bag:AddItem("sword"))
print(bag:AddItem("rock", 100))

bag.Capacity = 500
print(bag.Capacity)

bag.Position = Vector3.new(3.3, 4.6, 0.2)
print(bag.Position)

print(bag:Open(), bag.Opened)

print(pcall(function()
	bag.Count = 0
end))
```

It prints `true`, `false`, `100` (clamped by `Changing`), `3, 5, 0` (snapped; the `Changed` hook then moves `Grip` there), `box is open true`, `false … Count is a read-only property of Inventory`, and finally `added sword 1` once the signal handler runs.
