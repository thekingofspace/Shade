# Class inheritance

Every Shade instance class (`Part`, `Camera`, `Script`, …) is a class descriptor with a superclass chain. This page explains the generic `shade_class` crate first, then how Shade's instance model is built on it.

## The shade_class crate

`shade_class` is a small library in `crates/shade_class/src/lib.rs`. It has no dependencies and knows nothing about Shade. It gives you:

- class descriptors with a superclass chain,
- properties that are inherited and can be overridden,
- abstract classes,
- a registry that checks the hierarchy,
- method tables for virtual methods.

### The model

A `Model` says which types a class system works with. Shade has one model; the crate's own tests use another.

```rust
pub trait Model: Sized + 'static {
    type Object: 'static;
    type Value: 'static;
    type Kind: Copy + Sync + 'static;
    type Error: 'static;
    type Meta: Sync + 'static;
}
```

| Type | Meaning |
| --- | --- |
| `Object` | The thing properties are read from, for example an instance. |
| `Value` | What a property getter returns and a setter takes. |
| `Kind` | A tag that describes a property's type. |
| `Error` | What a setter returns when it refuses a value. |
| `Meta` | Extra data stored on every class. |

### Classes

A class is a `Class<M>`:

| Field | Type | Meaning |
| --- | --- | --- |
| `name` | `&'static str` | The class name. |
| `superclass` | `Option<&'static Class<M>>` | The parent class, or `None` for a root. |
| `is_abstract` | `bool` | Abstract classes describe shared behaviour and cannot be created. |
| `meta` | `M::Meta` | Model-specific data. |
| `properties` | `&'static [Property<M>]` | The properties this class declares itself. |
| `new_state` | `fn() -> Box<dyn ClassState>` | Builds the per-object state for a new object. |

Everything is `'static`. Classes are `static` items and a superclass is a reference to another `static`. That makes walking the chain free: no lookups, no allocation.

### Properties

A property is a `Property<M>`:

| Field | Meaning |
| --- | --- |
| `name` | The property name. |
| `kind` | The `M::Kind` tag. |
| `category` | A group name. Studio's Properties panel groups by it. |
| `read_only` | `true` if scripts and the editor may not set it. |
| `serialized` | `true` if it is saved to files. |
| `get` | `fn(&Object) -> Value` |
| `set` | `Option<fn(&Object, Value) -> Result<(), Error>>` |

`is_writable()` is `true` when the property is not read-only and has a setter. Getters and setters are plain function pointers, not closures, so a property can live in a `static` array.

### Walking the chain

| Method | Returns |
| --- | --- |
| `ancestry()` | An iterator over the class itself, then each superclass up to the root. |
| `superclasses()` | The same, without the class itself. |
| `root()` | The top of the chain. |
| `depth()` | How many superclasses the class has. |
| `is_a(name)` | `true` if the class or any superclass has that name. |
| `inherits(class)` | `true` if `class` is in the chain. This compares pointers, not names. |
| `is_instantiable()` | `true` if the class is not abstract. |
| `create_state()` | Calls `new_state`. |
| `find_in_chain(f)` | The first `Some` that `f` returns while walking up the chain. |
| `find_property(name)` | The nearest property with that name, starting at the class itself. |
| `declares_property(name)` | `true` if the class itself declares it (not inherited). |
| `all_properties()` | Every property the class has, inherited ones included. |

### Inherited and overridden properties

A class inherits every property of its superclasses. To override one, declare a property with the same name.

`find_property` starts at the class and walks up, so the most derived declaration wins. `all_properties` starts at the root and walks down. When a subclass declares a name that already exists, its property replaces the inherited one in the same position, so the order stays stable.

The crate's tests show this with three classes. `Animal` is abstract and declares `Name` and `Sound`. `Dog` overrides `Sound`. `Puppy` adds nothing.

```rust
let rex = Animal { name: "Rex".into() };
assert_eq!((PUPPY.find_property("Name").unwrap().get)(&rex), "Rex");
assert_eq!((PUPPY.find_property("Sound").unwrap().get)(&rex), "Woof");
let names: Vec<_> = PUPPY.all_properties().iter().map(|property| property.name).collect();
assert_eq!(names, ["Name", "Sound"]);
```

### Class state

Each object carries one boxed `ClassState`. The trait has a blanket implementation for every `Clone + Send + Sync + 'static` type, so any plain struct works:

```rust
pub trait ClassState: Any + Send + Sync {
    fn clone_state(&self) -> Box<dyn ClassState>;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}
```

`no_state()` returns a state of `()` for classes without data.

A class has exactly one state type. Inherited properties read the state with the type their superclass expects, so a subclass's `new_state` must build that same type. It may change the defaults. In Shade:

- `Script` and `ModuleScript` both build `ScriptState`, because `BaseScript`'s `SourcePath` reads `ScriptState`.
- `ScrollingFrame` builds `GuiObjectState { clips_descendants: true, active: true, ..GuiObjectState::default() }`.
- `PartLight` builds `LightState { range: 12.0, ..LightState::default() }`.

The other way round also works: a superclass whose subclasses use different state types can write getters that try each one. `GuiBase2d`'s `AbsolutePosition`, `AbsoluteSize` and `AbsoluteRotation` call `computed_rect`, which reads `GuiObjectState` and falls back to `LayerState`, so they work on both GUI objects and layers.

### Abstract classes

An abstract class (`is_abstract: true`) only exists to be inherited. `is_instantiable()` returns `false`, and Shade refuses to create one by name. Examples in Shade: `BaseInstance`, `ServiceInstance`, `BaseScript`, `BasePart`, `GuiObject`, `Light`.

### The registry

`Registry::new(&[&'static Class<M>])` checks a list of classes and fails with a `RegistryError` when:

| Error | Cause |
| --- | --- |
| `DuplicateClass(name)` | Two classes share a name. |
| `MissingSuperclass { class, superclass }` | A superclass is not in the list. The check compares pointers, so a different `static` with the same name does not count. |
| `CyclicInheritance(name)` | Following superclasses leads back to the class. |

Once built, a registry answers `get(name)`, `all()` (in the order you passed) and `subclasses_of(class)`.

### Method tables

A method table resolves virtual methods. You tell `Registry::method_table` which methods each class declares itself:

```rust
let table = registry.method_table(|class| match class.name {
    "Animal" => vec![("Speak", "generic"), ("Eat", "eat")],
    "Dog" => vec![("Speak", "bark")],
    _ => vec![],
});
assert_eq!(table.resolve("Puppy", "Speak"), Some(&"bark"));
assert_eq!(table.resolve("Puppy", "Eat"), Some(&"eat"));
```

For each class, the table walks from the root down to the class and lets each level replace what the level above declared. The result is a flat map per class, so `resolve(class_name, method)` is one hash lookup. `methods_of(class_name)` lists every method a class ends up with. The method type only needs to be `Clone`; Shade uses `mlua::Function`.

## How Shade plugs in

### InstanceModel

`crates/shade_core/src/instance/class.rs` defines Shade's model:

```rust
impl Model for InstanceModel {
    type Object = Instance;
    type Value = Variant;
    type Kind = PropertyKind;
    type Error = InstanceError;
    type Meta = ClassMeta;
}
```

It also names the generic types:

| Alias | Generic type |
| --- | --- |
| `ClassDescriptor` | `shade_class::Class<InstanceModel>` |
| `PropertyDescriptor` | `shade_class::Property<InstanceModel>` |
| `ClassRegistry` | `shade_class::Registry<InstanceModel>` |
| `MethodTable<F>` | `shade_class::MethodTable<F>` |

Here is a real descriptor, `Frame`. It declares no properties of its own. All of them come from the classes above it (the abstract `GuiObject` and its ancestors), so it builds the same `GuiObjectState` they read:

```rust
pub static FRAME: ClassDescriptor = ClassDescriptor {
    name: "Frame",
    superclass: Some(&GUI_OBJECT),
    is_abstract: false,
    meta: ClassMeta::new("▭").creatable(GUI_CATEGORY),
    properties: &[],
    new_state: || Box::new(GuiObjectState::default()),
};
```

`BaseInstance` is the root of every class. It declares `Name`, `ClassName`, `UUID`, `Parent` and `Archivable`. See [BaseInstance](../api/instance.md#baseinstance) for the Luau side.

### The global registry

`class_registry()` returns an `Arc<ClassRegistry>`. On first use it is built from `classes::all_classes()`, which joins `CORE_CLASSES` with one list per module (`LIGHTING_CLASSES`, `GUI_CLASSES`, `DETECTOR_CLASSES`, …). If the built-in hierarchy is invalid, it panics with `built-in class hierarchy is valid`.

Extensions add classes later with `register_classes(&[...])`, which appends them and rebuilds the registry. Two helpers read it:

- `creatable_classes()`: the classes Studio's Insert menu and `Instance.new` can make.
- `service_classes(filter)`: concrete services whose scope passes `filter`.

### ClassMeta

`ClassMeta` is the `Meta` of every Shade class. Build it with `ClassMeta::new(icon)` and chain the `const` builder methods:

```rust
meta: ClassMeta::new("◻").creatable(GUI_CATEGORY).parents(OBJECT_PARENTS),
```

This is `UIStroke`'s meta. `GUI_CATEGORY` is `"GUI"` and `OBJECT_PARENTS` is `&["GuiObject"]`.

| Field | Builder | Default | Meaning |
| --- | --- | --- | --- |
| `icon` | `new(icon)` | required | A short symbol stored with the class. Studio does not draw it; it paints its own vector icons (see [Adding a class](adding-a-class.md#10-add-a-studio-icon)). |
| `creatable` | `.creatable(category)` | `false` | `Instance.new` and Studio's Insert menu may create it. |
| `category` | `.creatable(category)` | `"Other"` | The Insert menu group. |
| `hidden` | `.hidden()` | `false` | Studio's Explorer does not show instances of the class. |
| `scope` | `.scope(scope)` | `ServiceScope::Client` | Which trees a service belongs to. |
| `parents` | `.parents(&[...])` | `&[]` | Classes the instance must be inside. Empty means anywhere. |
| `resolve_child` | `.resolver(fn)` | `None` | A fallback for child lookups by name. |

`ClassExt` adds helpers on `ClassDescriptor`: `creatable()` (true only if the meta says so and the class is not abstract), `icon()`, `category()`, `hidden()`, `is_service()`, `child_resolver()`, `required_parents()` and `accepts_parent(parent)`.

Things to know:

- Meta is not inherited. Each class sets its own. `PointLight`, `SpotLight`, `SurfaceLight` and `PartLight` each repeat `.parents(PART_PARENTS)`.
- The one exception is the child resolver: `child_resolver()` uses `find_in_chain`, so subclasses inherit it. `FileStorage` and `FileDirectory` use `.resolver(crate::vfs::resolve_file_storage_child)`, so `FileStorage.Name` reads from disk when no loaded child has that name.
- `parents` is checked by Studio (the Insert menu and the IPC `create` action, through `accepts_parent`). The engine itself does not refuse other parents when Luau or Rust sets `Parent`.

### Service scopes

Services are classes that inherit `ServiceInstance`. Each tree gets exactly one of each service that its scope allows, created by `instance::game`.

| `ServiceScope` | Where the service exists |
| --- | --- |
| `Client` | Scene trees (the client game). |
| `Server` | The server tree. |
| `Both` | Scene trees and the server tree. |
| `Shared` | The shared tree (`GameModuleService`). It is copied into the client and server games when they start. |
| `Studio` | Studio only. It is removed when a client game is built for play. |

Services can't be reparented, destroyed or cloned, and their `Name`, `Archivable` and `Parent` are locked (`Instance::is_identity_locked`).

### Instances

An `Instance` is an `Arc` around the class pointer, a UUID, a `parking_lot::RwLock` with the data (name, parent, children, state, attributes) and the instance's signals. Cloning an `Instance` clones the `Arc`, not the object.

There are two ways to create one:

| Call | Checks |
| --- | --- |
| `Instance::new("Folder")` | The class must be registered and creatable. Returns `Result<Instance, InstanceError>`. |
| `Instance::new_of(&FOLDER)` | None. Engine code uses it for services and other classes Luau may not create. |

`get_property(name)` and `set_property(name, value)` go through `class().find_property(name)`, so inherited and overridden properties just work. `set_property` coerces the value to the property's `PropertyKind` (for example the string `"Scriptable"` to an enum item), refuses read-only properties, calls the setter and then fires `Changed`.

### IsA

`Instance::is_a(name)` calls `Class::is_a`, which compares names along the chain:

```rust
let camera = Instance::new("Camera").unwrap();
assert!(camera.is_a("Camera"));
assert!(camera.is_a("BaseInstance"));
assert!(!camera.is_a("Folder"));
```

Luau's `IsA`, `FindFirstChildWhichIsA` and `FindFirstAncestorWhichIsA` use it. The generated typedefs include a `ClassName` type, a union of every registered class name, so luau-lsp can autocomplete the argument.

### Luau methods are virtual

Each script runtime builds its own method table in `scripting/instance_api.rs` (`build_method_table`). For each registered class it collects the methods that class declares, adds methods from extensions, and calls `registry.method_table(...)`.

Because of this, a subclass can replace a method. `BaseInstance` declares `WaitForChild`, which waits for a child to appear. `FileStorage` and `FileDirectory` declare their own `WaitForChild`, which loads the child from disk. Calling `WaitForChild` on any other instance still gets the base version.

When Luau reads `instance.Key`, the lookup order is:

1. a method from the method table,
2. a property from `find_property`,
3. a built-in signal (`Destroying`, `ChildAdded`, `ChildRemoved`, `Changed`, `AttributeChanged`),
4. class-specific members (for example `InputSinkDetector` signals),
5. members added by extensions,
6. a child with that name (including the class's child resolver).

So a child named like a method or property is hidden behind it. Use `FindFirstChild` in that case.

## Typed class handles

Rust code rarely passes a bare `Instance` around when it knows the class. Each class has a typed handle, a newtype around its parent's handle.

```rust
pub trait ClassHandle: Clone + Sized {
    fn descriptor() -> &'static ClassDescriptor;
    fn wrap_unchecked(instance: Instance) -> Self;
    fn instance(&self) -> &Instance;

    fn cast(instance: &Instance) -> Option<Self> {
        instance
            .class()
            .inherits(Self::descriptor())
            .then(|| Self::wrap_unchecked(instance.clone()))
    }

    fn into_instance(self) -> Instance {
        self.instance().clone()
    }
}
```

`cast` checks `inherits`, so casting to a superclass handle works: a `MeshPart` casts to `BasePart`. `Instance::cast::<T>()` is a shortcut for `T::cast(&instance)`.

Each handle derefs to its parent handle, and the chain ends at `Instance`. So a `Script` has `Script` methods, `BaseScript` methods and `Instance` methods:

```rust
let script = Script::new();
script.set_enabled(false);
script.set_source_path("scripts/Main.script.luau");
script.set_name("Main").unwrap();
let base: &BaseScript = &script;
assert_eq!(base.source_path(), "scripts/Main.script.luau");
let instance: Instance = script.clone().into_instance();
assert!(instance.cast::<BaseScript>().is_some());
assert!(instance.cast::<Folder>().is_none());
```

Handles are made with macros:

| Macro | Where | What it generates |
| --- | --- | --- |
| `class_handle!(Camera: Instance => CAMERA)` | `instance/handles.rs` | The newtype, `ClassHandle`, `Deref` to the parent and `From<Handle> for Instance`. |
| `creatable!(Camera => CAMERA)` | `instance/handles.rs` | `new()` and `Default`, both through `Instance::new_of`. |
| `state_handle!(PointLight: Light => POINT_LIGHT, LightState, creatable)` | `instance/props.rs` | The newtype, `ClassHandle` and `Deref`, plus `read` and `update` for the state type. With `creatable` it also adds `new()` and `Default`. |
| `part_handle!(Part: BasePart => PART)` | `instance/parts.rs` | Handles for the part family. |

New classes in `shade_core` use `state_handle!`. These macros are private to `shade_core`; an extension crate implements `ClassHandle` by hand.

Handles read and write state through `Instance`:

| Method | Closure gets | Lock | Fires `Changed` |
| --- | --- | --- | --- |
| `with_state` | `&T` | read | no |
| `with_state_mut` | `&mut T` | write | no |
| `update_state` | `&mut T` | write, released before firing | yes, once per changed property |

All three return `None` when the instance's state is not a `T`.

`state_handle!`'s `read` and `update` wrap `with_state` and `update_state` and panic if the instance has the wrong state type, which a correct cast rules out. [Adding a class](adding-a-class.md#how-changed-fires) explains when each one fires signals.
