# Testing

This page explains where Shade's tests live, how to write the three common kinds (plain unit tests, Luau runtime tests and headless Bevy tests), and how to check things by hand in Studio. Test builds are heavy, so it also explains how to keep runs small.

## Where tests live

| Kind | Where | Examples |
| --- | --- | --- |
| Unit tests | A `#[cfg(test)] mod tests` at the bottom of the module they test. | `shade_class/src/lib.rs`, `instance/mod.rs`, `gui/layout.rs`, `typedefs.rs`, `project.rs`, `shade_tween/src/lib.rs` |
| Headless Bevy tests | Unit tests that build a small `App` and run real systems. | `gui/input.rs`, `detector.rs`, `physics.rs`, `render/mod.rs` |
| Runtime tests | `crates/shade_core/tests/runtime.rs`, an integration test that runs Luau through the public API. | `task_library_orders_spawn_defer_delay_and_wait`, `require_runs_once_caches_by_uuid_and_reloads_clones` |

Studio has a few tests too (`gui_editor.rs`, `ui/mod.rs`), but building the Studio test binary is slow. Put logic you want to test in `shade_core` when you can.

## Running tests

Always name the crate. Never run `cargo test --workspace`: it builds test binaries for Studio, the player and the server.

```bash
cargo test -p shade_core -p shade_class -p shade_tween -p shade_extensions
```

That is the full library suite. Day to day, run only what covers your change, with a name filter and few build jobs:

```bash
cargo test -p shade_core -j 4 --lib layout_resolves
cargo test -p shade_core -j 4 --lib detectors_receive_clicks
cargo test -p shade_core -j 4 --test runtime require_runs_once
cargo test -p shade_class
```

`--lib` runs only the unit tests in `src/`. `--test runtime` runs only `tests/runtime.rs`. The filter matches any part of the test name. Prefix the command with `nice` if the build makes your machine sluggish.

## Plain unit tests

Instances, properties, signals and the layout engine work without a Bevy app or a Luau runtime. Create instances, call methods, assert. From `instance/mod.rs`:

```rust
#[test]
fn parenting_and_destroy() {
    let root = Instance::new("Folder").unwrap();
    let child = Instance::new("Folder").unwrap();
    child.set_name("Child").unwrap();
    child.set_parent(Some(&root)).unwrap();
    assert_eq!(root.find_first_child("Child", false), Some(child.clone()));
    assert!(root.set_parent(Some(&child)).is_err());
    child.destroy().unwrap();
    assert!(root.children().is_empty());
    assert!(child.set_parent(Some(&root)).is_err());
}
```

To check signals, bind a native handler that records what it receives. Native handlers run inside `fire`, so the record is ready right after the call:

```rust
let camera = Camera::new();
let fired = std::sync::Arc::new(Mutex::new(Vec::new()));
let sink = fired.clone();
camera.signals().changed.bind_native(None, move |args: &[Variant]| {
    sink.lock().push(args[0].display());
});
camera.set_camera_type(CameraType::Scriptable);
assert_eq!(*fired.lock(), ["CameraType"]);
```

Use `DataModel::new(None)` when the test needs a full game tree with services and a current camera.

## Runtime tests

`tests/runtime.rs` starts a real `ScriptRuntime` and checks what Luau prints. Its `Harness` sets everything up:

| Method | What it does |
| --- | --- |
| `Harness::new()` | Makes a temporary project folder with a `scripts/` folder, a `DataModel`, an `OutputSink`, a `SceneDirector` with the scenes `Main` and `Other`, and a runtime. The folder is deleted when the harness drops. |
| `write(relative, contents)` | Writes a file into the project folder. |
| `module(name, source)` | Writes `scripts/<name>.luau` and adds a `ModuleScript` with that `SourcePath` to `GameModuleService`. |
| `run(source)` | Runs Luau source with `ScriptRuntime::execute`. |
| `pump_until(done)` | Steps the runtime every 2 ms until `done` is true. Fails after 5 seconds and prints the output so far. |
| `pump_for(duration)` | Steps the runtime for a fixed time. |
| `printed()` | Every `print` line so far. |
| `lines(level)` | Output lines of one `OutputLevel`. |
| `expect_printed(&[...])` | Steps until enough lines were printed or an error appeared, then asserts there were no errors and the lines match exactly. |

A test runs some Luau and lists the lines it should print, in order:

```rust
#[test]
fn renaming_a_folder_fires_changed() {
    let harness = Harness::new();
    harness.run(
        r#"
        local folder = Instance.new("Folder")
        folder.Changed:BindAction("log", function(property) print("changed", property) end)
        folder.Name = "Renamed"
        task.wait()
        print(folder.Name)
        "#,
    );
    harness.expect_printed(&["changed Name", "Renamed"]);
}
```

Luau signal handlers run from the deferred queue, after the current code yields or ends. That is why the test calls `task.wait()` before the last `print`: it lets the handler run first.

More patterns from the existing tests:

- Change state from Rust before running Luau, to test that both sides see the same data (`rust_side_updates_are_visible_to_luau`).
- Use `harness.module` and `require` to test modules (`require_runs_once_caches_by_uuid_and_reloads_clones`, `cyclic_requires_fail_instead_of_deadlocking`).
- Write a file, add a `Script` to `GameScriptService` and call `harness.runtime.start()` to test script startup (`scripts_in_game_script_service_start_from_files`).
- To prove something does *not* happen, run `pump_for` and then check `harness.output.contains(...)` is false.
- Register a Rust function with `create_async_function` and call it from Luau (`async_rust_functions_yield_only_the_calling_coroutine`).

The `Harness` is private to `runtime.rs`, so add new runtime tests to that file.

## Headless Bevy app tests

To test a Bevy system, build an `App` with only the resources and systems it needs, set up the input, call `app.update()` and look at the result. No window and no GPU are needed.

The detector test in `detector.rs`:

```rust
let game = DataModel::new(None);
let workspace = game.workspace().unwrap();
let part = Part::new();
part.set_size(Vector3::new(4.0, 4.0, 4.0));
part.set_anchored(true);
part.set_parent(Some(workspace.instance())).unwrap();
let detector = Instance::new("InputSinkDetector").unwrap();
detector.set_parent(Some(part.instance())).unwrap();
crate::input::update_snapshot(|snapshot| {
    snapshot.viewport_size = Vec3::new(1280.0, 720.0, 0.0).truncate();
    snapshot.mouse_position = Vec3::new(640.0, 360.0, 0.0).truncate();
});
let mut app = App::new();
app.insert_resource(ActiveGame(Some(game.instance().clone())))
    .insert_resource(InputCapture::default())
    .init_resource::<InputQueue>()
    .add_systems(Update, process_detectors);
app.world_mut().resource_mut::<InputQueue>().0 = vec![message(InputPhase::Began, UserInputType::MouseButton1)];
app.update();
```

`message` is a helper in the test that builds an `InputMessage::Input`. After `update`, the test reads `InputQueue` to see which detector events were produced and checks `detector.get_property("Hovered")`.

Things to know:

- The input snapshot is a process-wide static. Set every field your test relies on with `crate::input::update_snapshot` before running the app.
- GUI input hit-tests against published layout trees. `gui/input.rs` lays out a `ScreenGui` with `layout::layout_layer` and calls `publish([&tree])` before it runs `process_gui_input`.
- Systems that need Bevy's `Time`, assets or transforms need the matching plugins. The physics test in `physics.rs` uses:

```rust
let mut app = App::new();
app.add_plugins((MinimalPlugins, TransformPlugin, bevy::asset::AssetPlugin::default()))
    .init_asset::<Mesh>()
    .add_plugins(ShadePhysicsPlugin)
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)))
    .insert_resource(SimulationSettings { enabled: true })
    .insert_resource(ActiveGame(Some(game.instance().clone())))
    .add_systems(Update, (pull_from_physics, dispatch_touches, push_to_physics, sync_assemblies).chain());
app.finish();
app.cleanup();
for _ in 0..240 {
    app.update();
}
```

`TimeUpdateStrategy::ManualDuration` makes every update advance time by exactly one 60 Hz step, so the result does not depend on how fast the machine is.

## Manual checks with Studio IPC

Some things are easier to check in the running editor than in a test: how something looks, or how Studio reacts to an edit. Studio listens for commands on localhost while a project is open, and `shade_studio ipc` is a command-line client for it. See [Studio IPC](../ipc.md) for the protocol.

Start Studio on a project, then send actions from another terminal:

```bash
cargo run -p shade_studio -- path/to/project
cargo run -p shade_studio -- ipc path/to/project ping
cargo run -p shade_studio -- ipc path/to/project help
cargo run -p shade_studio -- ipc path/to/project run '{"source": "print(workspace.Gravity)"}'
cargo run -p shade_studio -- ipc path/to/project output '{"limit": 5}'
cargo run -p shade_studio -- ipc path/to/project screenshot '{"path": "check.png"}'
```

The client reads the port and token from `.shade/ipc.json` in the project, so Studio must already be running on that project.

Useful actions:

| Action | Arguments | Use |
| --- | --- | --- |
| `tree` | `{ path?, depth? }` | See the instance tree. |
| `get` | `{ path, property? }` | Read one property, or all of them. |
| `set` | `{ path, property, value }` | Change a property. |
| `create` | `{ className, parent?, name?, properties? }` | Add an instance. |
| `delete` | `{ path }` | Remove an instance. |
| `run` | `{ source, target? }` | Run Luau like the command bar, against `scene`, `shared`, `server` or `client`. |
| `play`, `stop` | `{}` | Start and stop a play session. |
| `output` | `{ limit? }` | Read recent output lines. |
| `screenshot` | `{ path }` | Save a PNG of the Studio window. |

For a one-shot picture without IPC, `cargo run -p shade_studio -- path/to/project --screenshot shot.png` saves the window after a few frames and exits. Combine it with `--play` to start a play session first.

## Keep test runs small

- Run the tests that cover your change, not the whole suite. Use `--lib` or `--test runtime` and a name filter.
- Never use `--workspace`.
- Keep `-j` low (for example `-j 4`) so the build does not take over the machine.
- Prefer one focused test per feature over many small ones. Extend an existing test when it already sets up what you need.
- When a build check is enough, run `cargo build -p shade_core` instead of tests. When a visual check is cheaper, use Studio IPC.
- Keep tests fast. Avoid long `pump_for` waits and large frame counts.
