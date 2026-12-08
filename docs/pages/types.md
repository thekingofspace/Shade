# Generated types

Shade generates `types.d.luau`, a Luau definition file that describes every class, enum, datatype and global. luau-lsp reads it to give autocomplete and type checking for Shade scripts.

## When it is written

| Who | When | Where |
| --- | --- | --- |
| Studio | Every time it opens a project, before the project appears | The project root |
| `shade_player`, `shade_server` | On start, in the background, when running from a project folder | The project root |
| `shade_studio --write-types <dir>` | Once, then Studio exits | `<dir>` |
| `cargo run -p shade_core --example dump_types` | Once | Printed to standard output |

Studio, the player and the server only write the file when its contents changed. Compiled games run from a pack and never write it.

New projects get a `.vscode/settings.json` that points luau-lsp at the file:

```json
{
  "luau-lsp.types.definitionFiles": ["types.d.luau"]
}
```

See [Luau LSP](lsp.md) for the editor setup.

## Regenerating it

Open the project in Studio, or run:

```bash
cargo run -p shade_studio -- --write-types MyGame
```

To print the core definitions without starting Studio:

```bash
cargo run -p shade_core --example dump_types > types.d.luau
```

`dump_types` only links `shade_core`, so it leaves out the bundled extensions (such as TweenService). Studio and `--write-types` include them. Project extensions in `extensions/` are only linked into compiled builds, so their types are not in the file Studio writes.

## How the file is assembled

Each Rust module adds its own piece of the file with the `luau_types!` macro:

```rust
shade_core::luau_types!(shade_core::typedefs::TypeSection::ClassMembers("RunService"), 0, r#"
Heartbeat: GameBindableInput<number>
function IsServer(self): boolean
"#);
```

The arguments are a section, an order number and the Luau text. Fragments are collected at link time with `inventory`, so only crates that are linked into the program contribute.

| Section | Where it goes | Used for |
| --- | --- | --- |
| `TypeSection::Base` | The top of the file | Core types such as `EnumItem`, `Enum`, signals and datatypes. |
| `TypeSection::Declarations` | After the enums | Types that are not classes, such as `TweenInfo`, `Tween` and `RaycastParams`. |
| `TypeSection::ClassMembers("Class")` | Inside that class's block | Methods, signals and other members of one class. |
| `TypeSection::Globals` | Near the end | Globals such as `game`, `workspace`, `script`, `task` and the datatype constructors. |

Within a section, fragments are sorted by their order number.

The file is built in this order:

1. `Base` fragments.
2. Two types per enum: `Enum<Name>` for its items and `Enum<Name>_INTERNAL` for the enum itself. Enums listed in `typedefs::DISTINCT_ITEM_ENUMS` (only `Allocation`) also get one subtype per item, `Enum<Name>_<Item>`, so overloads can tell the items apart.
3. `Declarations` fragments.
4. `ClassName`, `ServiceMap`, `GetServiceFunction` and `CreatableMap`.
5. One `declare extern type` block per registered class, with its own properties and its `ClassMembers` fragments.
6. `Globals` fragments.
7. `declare Enum`, with one field per enum.
8. `declare Instance`, with `Instance.new`.

For example, the Camera enum and class come out like this:

```lua
declare extern type EnumCameraType extends EnumItem with end
declare extern type EnumCameraType_INTERNAL extends Enum with
	Freecam: EnumCameraType
	Scriptable: EnumCameraType
end

declare extern type Camera extends BaseInstance with
	CameraType: EnumCameraType
	CFrame: CFrame
	Position: Vector3
	FieldOfView: number
	ViewportSize: Vector2
	function ViewportPointToRay(self, x: number, y: number, depth: number?): Ray
	function ScreenPointToRay(self, x: number, y: number, depth: number?): Ray
	function WorldToViewportPoint(self, point: Vector3): (Vector3, boolean)
	function WorldToScreenPoint(self, point: Vector3): (Vector3, boolean)
	function GetScreenBounds(self, target: Instance): (Rect?, boolean)
	function IsOnScreen(self, target: Instance): boolean
end
```

### Property types

Each class block lists only the class's own properties. Inherited ones come through `extends`.

| Property kind | Luau type |
| --- | --- |
| Bool | `boolean` |
| Number | `number` |
| String, Uuid | `string` |
| Vector3, CFrame, Color3, Vector2, UDim, UDim2, Rect | the datatype of the same name |
| ColorSequence, NumberSequence | the datatype of the same name |
| Enum | `Enum<Name>`, for example `EnumCameraType` |
| Instance reference to class `X` | `X?` |
| Asset | `AssetRef?` |

## ClassName

`ClassName` is a union of every registered class name, sorted:

```lua
export type ClassName = "Animation" | "AnimationController" | "Animator" | "AssetService" | "Atmosphere" | "BaseInstance"
```

(Shortened here. The real line lists every class.) `IsA`, `FindFirstChildOfClass`, `FindFirstChildWhichIsA`, `FindFirstAncestorOfClass` and `FindFirstAncestorWhichIsA` take a `ClassName`, so luau-lsp completes class names and flags typos.

## ServiceMap and GetService

`ServiceMap` maps every service class name to its type:

```lua
export type ServiceMap = {
	Workspace: Workspace,
	FileStorage: FileStorage,
	GameScriptService: GameScriptService,
	GameModuleService: GameModuleService,
}
```

(The real map lists every service.) `GetService` is typed with it, so `game:GetService("Workspace")` has the type `Workspace`:

```lua
export type GetServiceFunction = <K>(self: DataModel, className: keyof<ServiceMap> & K) -> index<ServiceMap, K>
```

The `DataModel` block also gets one field per service, such as `Workspace: Workspace`, and `GetService: GetServiceFunction`.

`CreatableMap` does the same for creatable classes, and types `Instance.new`:

```lua
declare Instance: {
	new: <K>(className: keyof<CreatableMap> & K, parent: Instance?) -> index<CreatableMap, K>,
}
```

## Types from extensions

An extension adds types the same way as the engine: with `luau_types!` in its crate. The class block itself is generated from the extension's class descriptor, so the fragment only needs the members that are not properties.

The bundled TweenService extension adds its types like this:

```rust
luau_types!(shade_core::typedefs::TypeSection::Declarations, 100, r#"
declare extern type Tween with
	Instance: Instance
	TweenInfo: TweenInfo
	PlaybackState: "Begin" | "Playing" | "Paused" | "Completed" | "Cancelled"
	Completed: GameBindableInput<string>
	function Play(self): ()
	function Pause(self): ()
	function Cancel(self): ()
end
"#);

luau_types!(shade_core::typedefs::TypeSection::ClassMembers("TweenService"), 0, r#"
function Create(self, instance: Instance, info: TweenInfo | number, goals: { [string]: any }): Tween
function GetValue(self, alpha: number, easingStyle: EnumEasingStyle, easingDirection: EnumEasingDirection): number
"#);
```

The class must be registered for its `ClassMembers` fragment to appear. See [Building games](building.md#project-extensions) for writing an extension.

## Rules for fragments

- **No comments.** Generated files contain no `--` comments.
- **One member per line** in `ClassMembers`. Each non-empty line becomes one member of the class.
- **No generic methods.** Declaration files cannot have generic methods, so use a field with a function type instead. `GetService: GetServiceFunction` is an example.
- **Never declare `require`.** `declare function require` replaces Luau's built-in `require` and makes every require `any`.

## Class reference

The [class reference](api/classes/index.md) has one page per instance class. Like `types.d.luau`, it is generated from the class registry and the `ClassMembers` fragments, so regenerate it after adding a class or changing properties, methods or events:

```bash
cargo run -p shade_extensions --example class_docs
```

The example links the bundled extensions, so their classes (such as TweenService) get pages too. Pass a path to write into another `docs` folder; the default is the repository's. It writes:

| Output | Contents |
| --- | --- |
| `docs/pages/api/classes/<Class>.md` | One page per registered class. Pages of classes that no longer exist are deleted. |
| `docs/pages/api/classes/index.md` | Every class, grouped by area, and the inheritance tree. |
| `docs/pages/nav.json` | The **Class reference** section of the sidebar. Other sections are left as they are. |
| `docs/pages/scopes.json` | The scope label the site shows next to each service page's title: `Shared` (game and server scripts; scopes `Both` and `Shared`), `Game` (game scripts only; `Client`), `Server` or `Studio` (Studio plugins only). |

Files are only rewritten when their contents change. Don't edit the generated pages; edit the class notes or the engine and run the generator again.

| Part of a page | Comes from |
| --- | --- |
| Inherits, Inherited by, Abstract, Creatable, Service, Scope, Parent, Hidden | The class descriptor and its `ClassMeta` |
| Property names, types, Read only, Not saved, Hidden | The class's own `PropertyDescriptor`s |
| Property defaults | A fresh instance of each concrete class (`Instance::new_of`). An abstract class shows a default when all its concrete subclasses agree; a subclass whose default differs lists it under **Inherited defaults** |
| Methods, events and Luau-only fields | The class's `luau_types!(TypeSection::ClassMembers(...))` fragments |
| Summaries, descriptions, examples and extra sections | `docs/class-notes/<Class>.md` |
| See also | Headings in the other docs pages whose text is exactly the class name |

A page lists only the members its class declares. Inherited members stay on the page of the class that declares them, and the **Inherits** line links up the chain.

### Class notes

Hand-written text lives in `docs/class-notes/<Class>.md`, so running the generator never loses it. Write links as if the file were in `docs/pages/api/classes/`: `[Part](Part.md)`, `[World](../world.md)`.

````markdown
A one-line summary. The first paragraph is shown under the title and in the index.

More introduction, shown under the class facts.

## Properties

### CurrentCamera

Default: a Camera in Workspace

The camera the game view renders from.

## Methods

### GetPartBoundsInBox [yields]

Returns the parts whose bounds overlap a box.

## Events

### Touched(otherPart)

Fires when another part starts touching this one.

## Fonts

Any other heading becomes a section of its own on the page, above the member tables if it comes before them here, below them otherwise.

## Example

```lua
local part = Instance.new("Part")
```

## See also

- [World](../world.md)
````

- A `### Name` under **Properties**, **Methods** or **Events** describes that member. The first paragraph (the first sentence for methods and events) goes in the member table; a longer note also gets its own section on the page.
- `[yields]` after a method name marks it as yielding. Methods whose names end in `Async` are marked without it.
- Argument names after an event name, as in `### Touched(otherPart)`, are paired with the types from the fragment.
- A property note can start with `Default: text` to replace the default read from the engine, for values that are only set up later.
- Without an **Example**, a service page shows `game:GetService` and a creatable class shows `Instance.new`.
- The generator warns about notes for classes or members that don't exist, and lists the classes that have no notes yet.
