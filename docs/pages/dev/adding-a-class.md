# Adding a class

This page walks through adding a new instance class to `shade_core`, from the state struct to the Studio icon. It builds a made-up class called `Hint`, a small popup text attached to a GUI object. `Hint` is not part of Shade; it only shows each step with real code.

Read [Class inheritance](inheritance.md) first if you have not. The real classes `Shadable` (`instance/shadable.rs`) and `InputSinkDetector` (`instance/detector.rs`) are short and make good models.

## The plan

`Hint` will have:

| Member | Kind | Notes |
| --- | --- | --- |
| `Enabled` | `bool` property | |
| `Text` | `string` property | |
| `Offset` | `UDim2` property | Where the popup sits relative to its GUI object. |
| `Delay` | `number` property | Seconds, clamped to 0–10. |
| `Showing` | read-only `bool` property | Set by the engine, not by scripts. |
| `Show()`, `Hide()` | methods | |
| `Shown` | signal | Fires when `Show()` is called. |

It can only be inserted into a `GuiObject`.

These are the files you touch:

| Step | File |
| --- | --- |
| State, properties, descriptor, handle | `crates/shade_core/src/instance/hint.rs` (new) |
| Module and handle export, cleanup on destroy | `crates/shade_core/src/instance/mod.rs` |
| Registration | `crates/shade_core/src/instance/classes.rs` |
| Luau methods, signal, types | `crates/shade_core/src/scripting/instance_api.rs` |
| Studio icon | `crates/shade_studio/src/ui/icons.rs` |

## 1. Write the state struct

Each instance stores one state value. Put every field the class needs in one struct. It must be `Clone` (for `Clone()` and change tracking) and its fields must be `PartialEq` (to detect changes).

```rust
use std::collections::HashMap;
use std::sync::LazyLock;

use parking_lot::Mutex;
use uuid::Uuid;

use super::class::ClassMeta;
use super::classes::BASE_INSTANCE;
use super::props::{bool_property, number_property, readonly_property, state_handle, text_property, tracked_fields, udim2_property};
use super::{ClassDescriptor, Instance, Variant};
use crate::datatypes::UDim2;
use crate::signal::GameBindableInput;

#[derive(Clone, Debug, PartialEq)]
pub struct HintState {
    pub enabled: bool,
    pub text: String,
    pub offset: UDim2,
    pub delay: f32,
    pub showing: bool,
}

impl Default for HintState {
    fn default() -> Self {
        Self { enabled: true, text: String::new(), offset: UDim2::from_offset(0.0, -24.0), delay: 0.5, showing: false }
    }
}
```

The `Default` values are what a new `Hint` starts with, in Studio and in `Instance.new`.

## 2. Track the fields

`tracked_fields!` maps each field to the property name that changes when the field changes. It implements `TrackedState`, which `update_state` uses to fire `Changed`.

```rust
tracked_fields!(HintState {
    enabled => "Enabled",
    text => "Text",
    offset => "Offset",
    delay => "Delay",
    showing => "Showing",
});
```

List read-only fields too (`showing` here). The engine changes them, and scripts that listen to `Changed` or `GetPropertyChangedSignal("Showing")` should hear about it.

When one field backs several properties, implement `TrackedState` by hand. `CameraState` does this: a change to `cframe` reports `CFrame`, and also `Position` when the position moved.

## 3. Describe the properties

The macros in `instance/props.rs` build a `PropertyDescriptor` from a state type, a property name, a category and a field. All of them make a writable, serialized property, except `readonly_property!`.

| Macro | Arguments after `State, "Name", "Category", field` | Field type | Luau type |
| --- | --- | --- | --- |
| `bool_property!` | none | `bool` | `boolean` |
| `number_property!` | `min, max` (the setter clamps) | `f32` | `number` |
| `int_property!` | `min, max` (the setter rounds and clamps) | `i32` | `number` |
| `text_property!` | none | `String` | `string` |
| `path_property!` | none (trims, turns `\` into `/`) | `String` | `string` |
| `asset_property!` | an `AssetFilter` variant, like `Shader` | `String` | `AssetRef?` |
| `color_property!` | none | `Color3` | `Color3` |
| `vector2_property!` | none | `Vector2` | `Vector2` |
| `vector3_property!` | none | `Vector3` | `Vector3` |
| `cframe_property!` | none | `CFrame` | `CFrame` |
| `udim_property!` | none | `UDim` | `UDim` |
| `udim2_property!` | none | `UDim2` | `UDim2` |
| `rect_property!` | none | `Rect` | `Rect` |
| `color_sequence_property!` | none | `ColorSequence` | `ColorSequence` |
| `number_sequence_property!` | none | `NumberSequence` | `NumberSequence` |
| `enum_property!` | the Rust enum type and its descriptor, like `AutomaticSize, AUTOMATIC_SIZE` | a `ShadeEnum` | `Enum…` |
| `instance_ref_property!` | a class name literal, like `"BaseInstance"` | `WeakInstance` | `Class?` |
| `readonly_property!` | a `PropertyKind` variant and a closure | any | from the kind |

`readonly_property!` is read-only and not serialized. Its closure gets the state and returns a `Variant`:

```rust
readonly_property!(HintState, "Showing", "State", Bool, |state| Variant::Bool(state.showing))
```

The `category` groups properties in Studio's Properties panel. `serialized: true` means the value is saved to scene files. For a runtime-only property, override the field with struct update syntax, as `UserInputService` does:

```rust
PropertyDescriptor { serialized: false, ..bool_property!(InputServiceState, "MouseIconEnabled", "Mouse", mouse_icon_enabled) }
```

If no macro fits (a property that maps to several fields, or that needs validation), write the `PropertyDescriptor` literal yourself. `classes.rs` has many. In the setter, write through `classes::write`, which does not fire signals; `set_property` fires `Changed` itself after the setter returns.

## 4. Write the class descriptor

```rust
pub static HINT: ClassDescriptor = ClassDescriptor {
    name: "Hint",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("▭").creatable("GUI").parents(&["GuiObject"]),
    properties: &[
        bool_property!(HintState, "Enabled", "Behavior", enabled),
        text_property!(HintState, "Text", "Text", text),
        udim2_property!(HintState, "Offset", "Layout", offset),
        number_property!(HintState, "Delay", "Behavior", delay, 0.0, 10.0),
        readonly_property!(HintState, "Showing", "State", Bool, |state| Variant::Bool(state.showing)),
    ],
    new_state: || Box::new(HintState::default()),
};
```

- `superclass` is `BASE_INSTANCE` for most classes. Inherit a richer class only if you need its properties; then build the same state type it uses (see [Class state](inheritance.md#class-state)).
- `creatable("GUI")` puts it in the Insert menu under `GUI` and allows `Instance.new("Hint")`.
- `parents(&["GuiObject"])` makes Studio insert it only into GUI objects.

## 5. Register the class

Put the class in a list at the bottom of the module:

```rust
pub static HINT_CLASSES: [&ClassDescriptor; 1] = [&HINT];
```

In `instance/mod.rs`, declare the module and export the handle:

```rust
pub mod hint;
pub use hint::Hint;
```

In `instance/classes.rs`, chain the list into `all_classes()`:

```rust
.chain(super::detector::DETECTOR_CLASSES.iter())
.chain(super::hint::HINT_CLASSES.iter())
.chain(super::plugin::PLUGIN_CLASSES.iter())
```

The registry checks the hierarchy the first time it is used. A duplicate name or an unregistered superclass panics at startup, so you notice right away. Existing lists put each superclass before its subclasses; keep that order.

That is all the engine needs. Studio's Insert menu, Explorer and Properties panel, scene saving and loading, `Clone()`, Luau property access and `types.d.luau` all read the descriptor.

## 6. Add a typed handle

```rust
state_handle!(Hint: Instance => HINT, HintState, creatable);
```

This gives you `Hint::new()`, `Default`, `ClassHandle` (so `instance.cast::<Hint>()` works), `Deref` to `Instance`, and two state helpers:

```rust
let hint = Hint::new();
hint.update(|state| {
    state.text = "Press E to open".into();
    state.delay = 0.25;
});
let showing = hint.read(|state| state.showing);
```

Add small getters and setters when other Rust code will use them often:

```rust
impl Hint {
    pub fn text(&self) -> String {
        self.read(|state| state.text.clone())
    }

    pub fn set_text(&self, text: impl Into<String>) {
        let text = text.into();
        self.update(|state| state.text = text);
    }
}
```

`update` writes the state directly, so it skips the clamping the property setter does. If a field has limits, re-apply them in the handle, the way `Camera::update` clamps `field_of_view` after the closure runs.

## 7. Add Luau methods

Methods live in `scripting/instance_api.rs`. Write a function that returns the class's methods. The first argument of every method is the instance it was called on.

```rust
fn set_hint_showing(this: &Instance, showing: bool) -> mlua::Result<()> {
    this.update_state(|state: &mut crate::instance::hint::HintState| state.showing = showing)
        .ok_or_else(|| Error::runtime(format!("{} is not a Hint", this.class_name())))?;
    if showing {
        crate::instance::hint::shown_signal(this).fire(Vec::new());
    }
    Ok(())
}

fn hint_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        ("Show", method(lua, |_, this: Instance| set_hint_showing(&this, true))?),
        ("Hide", method(lua, |_, this: Instance| set_hint_showing(&this, false))?),
    ])
}
```

Then add an arm to the `match class.name` in `build_method_table`:

```rust
"Hint" => hint_methods(lua)?,
```

Methods are inherited. If `Hint` had subclasses, they would get `Show` and `Hide` too, and could replace them by declaring their own.

A method that has to wait for disk, network or heavy work must not block. Wrap it with `wrap_yielding`, as described in [Scripting internals](scripting-internals.md#yielding-from-rust).

## 8. Add a signal

Property signals come for free. `hint.Changed` and `hint:GetPropertyChangedSignal("Text")` already work, because `set_property` and `update_state` fire them.

For an event that is not a property change, keep one `GameBindableInput` per instance. `InputSinkDetector` keeps its signals in a map keyed by UUID (`detector.rs`). Do the same in `hint.rs`:

```rust
static SHOWN: LazyLock<Mutex<HashMap<Uuid, GameBindableInput>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn shown_signal(instance: &Instance) -> GameBindableInput {
    SHOWN.lock().entry(instance.uuid()).or_insert_with(|| GameBindableInput::new("Shown")).clone()
}

pub fn release(instance: &Instance) {
    if let Some(signal) = SHOWN.lock().remove(&instance.uuid()) {
        signal.disconnect_all();
    }
}
```

`shown_signal` returns a clone, so the map's lock is released before anyone fires the signal.

Expose it to Luau in `index` (in `instance_api.rs`), next to the `InputSinkDetector` branch and before the child lookup at the end:

```rust
if instance.class_name() == "Hint" && key == "Shown" {
    let signal = crate::instance::hint::shown_signal(instance);
    return lua.create_userdata(LuaSignal(signal)).map(Value::UserData);
}
```

Free it when the instance is destroyed, in `release_runtime_state` in `instance/mod.rs`:

```rust
if instance.class_name() == "Hint" {
    hint::release(instance);
}
```

## 9. Add the Luau types

Properties are added to `types.d.luau` automatically from the descriptor. Methods and signals are not; add a `luau_types!` fragment for the class, next to the methods:

```rust
crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("Hint"), 0, r#"
Shown: GameBindableInput<()>
function Show(self): ()
function Hide(self): ()
"#);
```

The generator puts these lines inside `declare extern type Hint extends BaseInstance with … end`. Do not write `--` comments in fragments, and do not declare generic methods; use a function-typed field instead. See [Luau types](../types.md).

Scripts can now use the class:

```lua
local frame = Instance.new("Frame")
local hint = Instance.new("Hint")
hint.Text = "Press E to open"
hint.Offset = UDim2.fromOffset(0, -32)
hint.Parent = frame

hint.Shown:BindAction("log", function()
	print("shown", hint.Text)
end)
hint:GetPropertyChangedSignal("Showing"):BindAction("watch", function()
	print("showing is now", hint.Showing)
end)
hint:Show()
```

## 10. Add a Studio icon

Studio draws vector icons, because egui's font lacks most emoji. The icon string in `ClassMeta` is not drawn. In `crates/shade_studio/src/ui/icons.rs`:

1. Add a variant to `pub enum Icon`:

   ```rust
   Hint,
   ```

2. Paint it in `paint`. The canvas is 16 by 16 units. `Canvas` has `line`, `closed`, `fill`, `circle`, `disc`, `rect`, `rect_fill`, `arc` and `arrow_head`. The `match` has no catch-all arm, so the build fails until you add one.

   ```rust
   Icon::Hint => {
       c.rect(1.5, 2.5, 14.5, 10.5, 1.5, 1.2);
       c.fill(&[(4.5, 10.5), (8.0, 10.5), (4.5, 14.0)], color);
   }
   ```

3. Map the class name in `for_class`:

   ```rust
   "Hint" => Icon::Hint,
   ```

4. Optionally give it a color in `tint`. GUI classes use `Color32::from_rgb(120, 200, 150)`. Without a tint the icon uses the text color.

Without step 3 the class shows `Icon::Generic`.

## 11. Test it

One focused unit test at the bottom of `hint.rs` is enough to prove the state and change tracking:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bulk_updates_fire_changed_once_per_property() {
        let hint = Hint::new();
        let fired = std::sync::Arc::new(Mutex::new(Vec::new()));
        let sink = fired.clone();
        hint.signals().changed.bind_native(None, move |args: &[Variant]| {
            sink.lock().push(args[0].display());
        });
        hint.update(|state| {
            state.text = "A".into();
            state.text = "B".into();
            state.delay = 1.0;
        });
        assert_eq!(*fired.lock(), ["Text", "Delay"]);
        assert_eq!(hint.get_property("Text").unwrap(), Variant::String("B".into()));
    }
}
```

Run only that test:

```bash
cargo test -p shade_core --lib bulk_updates_fire_changed
```

To test the Luau side, add a test to `crates/shade_core/tests/runtime.rs`. See [Testing](testing.md).

## How Changed fires

There are three ways to change an instance's state. Pick the one that matches what you are doing.

| Path | Used by | Signals |
| --- | --- | --- |
| `set_property(name, value)` | Luau assignments, Studio edits and undo, IPC `set` | The setter writes the field (without signals). Then `set_property` fires `Changed(name)` and the property's own signal once. |
| `update_state(closure)` | Rust code that changes one or more fields, through a handle's `update` | Fires `Changed` once for each property whose value differs after the closure, in `tracked_fields!` order. |
| `with_state_mut(closure)` | Runtime data that is not a property | Never fires. |

Loading a scene calls each property's setter directly (`apply` in `project.rs`), not `set_property`. Loading fires no signals, and it can restore a read-only property that still has a setter, such as `FileAsset.AssetPath`.

`update_state` works like this:

1. It checks whether anything listens: a binding on `Changed`, or on any `GetPropertyChangedSignal` signal of the instance. If nothing does, it runs the closure under the write lock and returns. There is no clone and no diff.
2. Otherwise, under the write lock, it clones the state, runs the closure and calls `TrackedState::changed_properties(&before, &after)`.
3. It releases the lock.
4. It fires `Changed(property)` for each changed property, then that property's own signal.

Because the diff compares the state before and after the whole closure, a field that changes several times inside one `update` is reported once. If it ends with its old value, nothing fires. This test from `instance/mod.rs` shows it:

```rust
camera.update(|state| {
    state.cframe = CFrame::from_position(1.0, 2.0, 3.0);
    state.field_of_view = 90.0;
    state.field_of_view = 80.0;
});
assert_eq!(*fired.lock(), ["CFrame", "Position", "FieldOfView"]);
```

Luau handlers bound to these signals do not run inside `update_state`. They are queued on the scheduler's deferred queue and run in new coroutines when the current Lua work finishes. Rust handlers bound with `bind_native` run immediately, after the lock is released.

Two mistakes to avoid:

- Calling `update_state` from inside a property setter. `set_property` would then fire `Changed` twice. Setters use `classes::write`.
- Changing a property's data with `with_state_mut`. Scripts would see the new value but get no `Changed`. Use `update_state`.

## Checklist

- State struct is `Clone`, fields are `PartialEq`, `Default` holds the starting values.
- `tracked_fields!` (or a manual `TrackedState`) lists every property, read-only ones included.
- Descriptor has the right superclass, meta and properties.
- The class list is chained into `all_classes()`.
- `state_handle!` handle, exported from `instance/mod.rs`.
- Luau methods in `build_method_table`, custom signals in `index`, cleanup in `release_runtime_state`.
- A `luau_types!` fragment for methods and signals.
- A Studio icon.
- One focused test.
- No comments in the code.
