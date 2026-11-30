# Scripting internals

This page explains how Shade runs Luau: the runtime, the scheduler, signals, `require`, the prelude and extensions. The code is in `crates/shade_core/src/scripting/`, plus `signal.rs` and `extension.rs`.

## The runtime

A `ScriptRuntime` is one Luau state (`mlua::Lua`) attached to one game tree. Studio's play session, the player and the server each create one; a scene switch drops the old runtime and creates a new one.

It holds two things:

| Field | Type | Meaning |
| --- | --- | --- |
| `lua` | `mlua::Lua` | The Luau VM. It is only touched on the main thread. |
| `shared` | `RuntimeHandle` (`Arc<RuntimeShared>`) | Everything Rust needs: the scheduler, the game, the output sink, the scene director, network state, the module cache, the method table and more. |

The handle is stored as Lua app data. Any Rust function called from Luau can get it back:

```rust
let runtime = runtime_handle(lua)?;
runtime.output.info("hello");
```

In a Bevy app the runtime lives in the `ScriptRuntimeSlot` resource (`ScriptRuntimeSlot(pub Option<ScriptRuntime>)`).

### RuntimeConfig

`ScriptRuntime::new(game, config)` takes the game root and a `RuntimeConfig`. Build the config with `RuntimeConfig::new(project_root, output, scenes)` and these builder methods:

| Method | Sets | Default |
| --- | --- | --- |
| `in_studio(bool)` | `is_studio` | `false` |
| `with_persistent(Option<PersistentGlobals>)` | Where `MemoryService` tables survive between runtimes | `None` |
| `with_connection(Option<ConnectionSlot>)` | The network connection | `None` |
| `with_network(Option<NetworkHub>)` | The same, from a hub | `None` |
| `with_role(NetworkRole)` | `Client` or `Server` | `Client` |
| `with_environment(Option<Environment>)` | Decrypted environment secrets | `None` |

The server builds its runtime like this:

```rust
let config = RuntimeConfig::new(project.root(), OutputSink::new(), SceneDirector::default())
    .with_role(NetworkRole::Server)
    .with_network(Some(hub.clone()))
    .with_environment(environment);
let runtime = ScriptRuntime::new(server_game, config)?;
runtime.start();
```

### What ScriptRuntime::new does

1. Creates the Lua state and installs an interrupt that enforces the execution budget.
2. Creates the root table for `MemoryService` and restores saved tables from `PersistentGlobals`, if any.
3. Loads `prelude.luau` and takes `wrapYielding`, `runModule`, the resume tags, the `MemoryService` methods and the global overrides from it.
4. Builds `require`, the signal `Wait` function and the instance method table.
5. Stores `RuntimeShared` as app data.
6. Registers the globals: datatypes (`Vector3`, `CFrame`, `Vector2`, `UDim`, …), `Enum`, `task`, `Instance`, `RaycastParams`, `OverlapParams`, `game`, `workspace`, `require`, `print`, `warn` and `loadstring`.
7. Calls `setup_runtime` on every extension.
8. Applies the prelude's overrides (`table`, `pairs`, `ipairs`, `next`), sets `_G` to `nil` and turns on Luau's sandbox.

### Running scripts

| Method | What it does |
| --- | --- |
| `start()` | Preloads the chunks of every `ModuleScript` in the game, then runs every enabled `Script` under `GameScriptService` (client role) or `ServerScriptService` (server role). |
| `run_script(script)` | Loads the script's `SourcePath` (on a background thread if it is not cached) and spawns it. |
| `execute(chunk_name, source)` | Compiles a string and spawns it. Tests and tools use it. |
| `step()` | One frame of work: network input, `AssetAdded`, the scheduler, network output. |
| `close(timeout)` | Runs `BindToClose` handlers and steps until they finish or time out. |

Each script gets its own environment table that holds `script` and falls back to the globals. Source files are read with `pack::read` and compiled on `spawn_blocking`, so packed builds and plain projects take the same path. A file that starts with `BYTECODE_MAGIC` (`\0SHADEBC1`) is already compiled bytecode. Compiled chunks are cached by path.

### Instances in Luau

An instance is passed to Luau as `LuaInstance` userdata. `Instance` implements `IntoLua` and `FromLua`, so Rust functions can take and return `Instance` directly. The runtime keeps a weak-valued cache, so the same instance always becomes the same userdata and `==` works.

Reading `instance.Key` resolves a method, a property, a signal or a child, in that order. See [Luau methods are virtual](inheritance.md#luau-methods-are-virtual) for the full order. Writing `instance.Key = value` only accepts properties and goes through `set_property`.

## The scheduler

Lua is only ever resumed by the `Scheduler` (`scripting/scheduler.rs`), on the main thread. It has three sources of work:

| Source | Type | Filled by |
| --- | --- | --- |
| Deferred queue | `VecDeque<Pending>` | `defer`, `queue`, `queue_thread`, `queue_function`, signal handlers |
| Timers | a binary heap ordered by wake time | `delay`, `wait`, `schedule`, `schedule_callback` |
| Completion channel | a crossbeam channel | `SchedulerRemote` from other threads |

A `Pending` is a target (a function or a thread), resume arguments (`ResumeArgs`) and an optional guard.

### Resume rules

`Scheduler::run(lua, pending)` resumes one target:

1. If the pending has a guard that is already set, it is skipped. Otherwise the guard is set. Several wake-ups can share one guard and only the first one resumes the thread; `WaitForChild` uses this so that "child appeared" and "timeout" cannot both resume it.
2. A function target gets a new coroutine. A thread that is not resumable (running or dead) is skipped.
3. The thread is resumed. An error is printed to the output with a traceback.
4. When the outermost resume returns, the deferred queue is flushed.

`Scheduler::step(lua)` runs once per frame. It drains the completion channel, runs every due timer, then flushes the deferred queue. A flush runs up to 64 rounds (`MAX_DEFER_ROUNDS`); work queued in the last round waits for the next flush.

A single resume may run for at most 10 seconds (`DEFAULT_EXECUTION_BUDGET`, changed with `set_execution_budget`). After that the interrupt raises `Script timeout: exhausted allowed execution time` in the script, and the runtime keeps going.

### The task library

| Luau | Scheduler |
| --- | --- |
| `task.spawn(f, ...)` | `spawn`: resumes now. |
| `task.defer(f, ...)` | `defer`: deferred queue. |
| `task.delay(seconds, f, ...)` | `delay`: a timer. |
| `task.wait(seconds)` | `wait`, through `wrapYielding`: a timer resumes the caller with the elapsed time. |
| `task.cancel(thread)` | `cancel`: removes the thread's queued resumes and timers, then closes the coroutine. |

The runtime tests pin down the order:

```lua
print("a")
task.spawn(function() print("b") task.wait() print("e") end)
task.defer(function() print("d") end)
print("c")
```

This prints `a`, `b`, `c`, `d`, then `e` on a later step.

### Work from other threads

Another thread must never touch Lua. It sends the work back instead, through a `SchedulerRemote` from `Scheduler::remote()`. The remote is `Clone + Send`.

| Method | Effect on the next `step` |
| --- | --- |
| `resume(thread, args)` | Resumes the thread with `args`. |
| `resume_pending(pending)` | Runs a full `Pending`, guard included. |
| `run(job)` | Calls `job(&Lua)` on the main thread. |

### Yielding from Rust

Luau code calls functions like `task.wait`, `WaitForChild`, `require` and `LoadAsync` as if they return normally. Under the hood they yield only the calling coroutine while the work happens elsewhere. `wrapYielding` in `prelude.luau` makes this work:

```lua
local function wrapYielding(impl)
	return function(...)
		if not isyieldable() then
			error("attempt to yield from a non-yieldable context", 2)
		end
		return suspend(impl(running(), ...))
	end
end
```

The Rust implementation receives the calling thread first, then the Luau arguments. It returns a boolean, then values:

- `true, values...` returns the values right away. Use it when the answer is already known, like a cached module or a child that already exists.
- `false` yields the coroutine. Later, something resumes the thread with `ResumeArgs::success(inner)` (the call returns the inner values) or `ResumeArgs::Failure(message)` (the call raises an error).

Here is a function that counts characters on a background thread. `runtime` is a `RuntimeHandle`, from `runtime_handle(lua)` or from an extension's `setup_runtime`:

```rust
let implementation = lua.create_function(|lua, (thread, text): (Thread, String)| {
    let remote = runtime_handle(lua)?.scheduler.remote();
    shade_core::tasks::spawn_blocking(move || {
        let count = text.chars().count() as f64;
        remote.resume(thread, ResumeArgs::success(ResumeArgs::Variants(vec![Variant::Number(count)])));
    });
    Ok(false)
})?;
let count_async = runtime.wrap_yielding(implementation)?;
```

Inside `shade_core`, method builders get `wrap_yielding` as a `&Function` argument and call `wrap_yielding.call::<Function>(implementation)`.

For async Rust, `RuntimeShared::create_async_function` does all of this. It runs the future on the shared tokio runtime and resumes the caller with the result. The runtime tests use it like this:

```rust
let double = harness.runtime.shared().create_async_function(lua, |value: f64| async move {
    tokio::time::sleep(Duration::from_millis(20)).await;
    Ok(value * 2.0)
})?;
```

`ResumeArgs` has these variants:

| Variant | Becomes |
| --- | --- |
| `None` | no values |
| `Values(MultiValue)` | the Lua values as they are |
| `Variants(Vec<Variant>)` | the variants converted to Lua |
| `Elapsed(Instant)` | seconds since that instant |
| `Callback(ResumeCallback)` | whatever the closure builds on the main thread, for values that need `&Lua` |
| `Success(Box<ResumeArgs>)` | the inner values, marked as a normal return for `wrapYielding` |
| `Failure(String)` | an error raised in the caller |

## Signals

Every event in Shade is a `GameBindableInput` (`signal.rs`): instance events, property signals, input, `RunService`, sound events and so on. It is an `Arc`, so clones share the same bindings.

### Binding

| Method | Handler | Runs |
| --- | --- | --- |
| `bind_native(id, handler)` | a Rust closure `Fn(&[Variant])` | immediately, inside `fire` |
| `bind_native_once(handler)` | the same, removed after one call | immediately |
| `bind_lua(id, function, scheduler)` | a Luau function | in a new coroutine, through the deferred queue |
| `bind_lua_once(id, function, scheduler)` | the same, removed after one call | deferred |
| `resume_on_fire(thread, scheduler)` | a waiting coroutine (`Wait`) | deferred, once |

Each binding returns a `Binding`, a weak handle with `is_connected()`, `id()`, `destroy()` and `fire(args)` (which fires only that binding). Binding with an id that is already used replaces the old binding. Other methods on the signal are `unbind(id)`, `find(id)`, `has_bindings()`, `binding_count()` and `disconnect_all()`.

`fire` copies the handlers under the signal's lock (and drops one-shot bindings), releases the lock, then calls them. Native handlers run on the spot. Luau handlers are only queued, so firing a signal never runs Luau inline.

Check `has_bindings()` before building expensive arguments. `Instance::update_state` does this to skip change tracking when nobody listens.

### SignalArgs

`fire(Vec<Variant>)` is the common case. `fire_args(SignalArgs)` takes any of:

| Variant | Use it for |
| --- | --- |
| `Variants(Vec<Variant>)` | plain values: numbers, strings, instances, datatypes |
| `Lua(MultiValue)` | values that are already Lua values, like userdata from Luau's own `Fire` |
| `Builder(ArgsBuilder)` | values that must be created on the main thread, with `&Lua` |

Native handlers always receive `&[Variant]`. `Lua` values are converted; a `Builder` gives native handlers an empty slice.

### The Luau side

In Luau a signal is a `LuaSignal` userdata with `BindAction(id, callback)`, `Once(id, callback)`, `UnbindAction(id)`, `FindBinding(id)`, `Fire(...)`, `Wait()` / `WaitNext()` and `Name`. `BindAction` and `Once` return a `GameBinding` with `Destroy()` and `Fire(...)`.

When a script binds a callback, `RuntimeShared::track_binding` remembers it under the script's UUID. When the script instance is destroyed, all its bindings are destroyed with it.

## require and module caching

`require` (`scripting/require.rs`) is a yielding function. It accepts a `ModuleScript` instance, or a string path that is looked up under `GameModuleService`, split on `/` or `.`:

```lua
local Counter = require(game:GetService("GameModuleService").Counter)
local Same = require("Counter")
```

The cache is per runtime and keyed by the module's UUID. Each entry is `Loading`, `Loaded(value)` or `Failed(message)`.

1. The first `require` of a module marks it `Loading`, loads its chunk (from the chunk cache or on a background thread) and runs it in its own coroutine through the prelude's `runModule`, which calls the module with `pcall`.
2. Any other coroutine that requires it meanwhile is added as a waiter and yields.
3. When the module returns, `settle` stores the result and queues every waiter with a guarded resume. A module must return exactly one value; otherwise it fails with `Module code did not return exactly one value`.
4. Later requires return the cached value right away.

A module that errors is cached as failed, and every later require raises `Requested module experienced an error while loading: …`. Requires that wait on each other in a loop are detected (`ModuleCache::would_cycle`) and fail with `Cyclic require detected while loading …` instead of hanging. Because the key is the UUID, a `Clone()` of a module is a new module and loads again.

## The prelude and MemoryService

`prelude.luau` runs once per runtime before any script. It returns a table with:

| Key | Purpose |
| --- | --- |
| `wrapYielding` | Turns a Rust implementation into a yielding Luau function (see [Yielding from Rust](#yielding-from-rust)). |
| `runModule` | Runs a module body under `pcall` and reports the result to `require`. |
| `resumeOk`, `resumeFail` | Frozen tables used as tags by `ResumeArgs::Success` and `ResumeArgs::Failure`. |
| `memory` | The `MemoryService` implementation. |
| `globals` | Replacements for `table`, `pairs`, `ipairs` and `next`. |

Shade has no `_G`. `MemoryService` replaces it with named tables that outlive scene switches. Its methods (`GetTable`, `SetTable`, `Increment`, `Update`, `IsStorable`, …) are Luau functions from the prelude, put into the method table for the `MemoryService` class.

- Tables only accept booleans, numbers, strings and nested tables of those. Keys must be strings or numbers. Metatables and reference cycles are refused.
- `GetTable(name)` returns a frozen proxy. Writes go through checks and store copies, so a script cannot keep a reference into the stored data.
- The wrapped `table`, `pairs`, `ipairs` and `next` understand proxies, so ordinary loops and `table.insert` work on them.
- When a runtime is dropped, its tables are encoded into `PersistentGlobals`. The next runtime with the same `PersistentGlobals` (the scene director passes one along) restores them.

## Globals

Globals are set while the runtime is built, before Luau's sandbox is turned on. To add one later, use `ScriptRuntime::define_global`. It clears the global table's read-only flag, sets the value and sets the flag again:

```rust
runtime.define_global("plugin", LuaPlugin(plugin.clone()))?;
```

Studio uses this to give plugin scripts their `plugin` global. Extensions that need a global set it in `setup_runtime`, which runs before the sandbox is turned on.

Every global needs a type. Add it with a `luau_types!(TypeSection::Globals, …)` fragment (see [Luau types](../types.md)).

## Extensions

An extension adds classes, enums, Luau members and Bevy systems without touching `shade_core`. `shade_tween` is the bundled example.

### The ShadeExtension trait

Every hook except `name` has an empty default.

| Hook | Called |
| --- | --- |
| `name()` | At registration. Must be unique; a second extension with the same name is ignored. |
| `classes()` | At registration. The classes are added to the class registry. |
| `enums()` | At registration, before the classes. |
| `lua_methods(lua, class)` | For each new runtime, once per registered class, while building the method table. Return methods for the classes you own. |
| `index(lua, instance, key)` | When Luau reads `instance.key` and no method, property, built-in signal or built-in member matched. Return `Some(value)` to answer. |
| `setup_runtime(lua, runtime)` | For each new runtime, after the built-in globals and before the sandbox. |
| `setup_network(hub)` | When a `NetworkHub` is created. |
| `build(app)` | Once, when the extension is installed into a Bevy app. Add systems and resources here. The headless server never calls it. |

### Registering

`shade_core::shade_extension!(MyExtension)` submits the extension through `inventory`, so it registers itself when its crate is linked. The binaries then call one of:

| Call | Used by | Calls `build` |
| --- | --- | --- |
| `shade_extensions::install(&mut app)` (`extension::install_linked`) | Studio, the player | yes |
| `shade_extensions::install_headless()` (`extension::register_linked_headless`) | the server | no |
| `app.add_shade_extension(MyExtension)` (`ShadeAppExt`) | tests, custom apps | yes |

To bundle an extension with the engine, make it a crate under `crates/`, add it as a dependency of `shade_extensions` and re-export it there (`pub use my_extension;`) so the linker keeps it.

### A small extension

```rust
use mlua::{Function, Lua};
use shade_core::extension::ShadeExtension;
use shade_core::instance::classes::SERVICE_INSTANCE;
use shade_core::instance::{ClassDescriptor, ClassMeta, Instance, ServiceScope};

pub static GREETING_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "GreetingService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("◇").scope(ServiceScope::Both).hidden(),
    properties: &[],
    new_state: shade_core::instance::classes::no_state_box,
};

pub struct GreetingExtension;

shade_core::shade_extension!(GreetingExtension);

impl ShadeExtension for GreetingExtension {
    fn name(&self) -> &'static str {
        "greeting"
    }

    fn classes(&self) -> Vec<&'static ClassDescriptor> {
        vec![&GREETING_SERVICE]
    }

    fn lua_methods(&self, lua: &Lua, class: &'static ClassDescriptor) -> mlua::Result<Vec<(&'static str, Function)>> {
        if !std::ptr::eq(class, &GREETING_SERVICE) {
            return Ok(Vec::new());
        }
        Ok(vec![("Greet", lua.create_function(|_, (_, name): (Instance, String)| Ok(format!("Hello, {name}")))?)])
    }
}

shade_core::luau_types!(shade_core::typedefs::TypeSection::ClassMembers("GreetingService"), 0, r#"
function Greet(self, name: string): string
"#);
```

Because the service has scope `Both`, every scene and server tree gets one, and scripts can call `game:GetService("GreetingService"):Greet("world")`.

The extension crate needs `shade_core` and `mlua` (from the workspace) as dependencies, plus `bevy` if it implements `build`.
