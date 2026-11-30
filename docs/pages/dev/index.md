# For developers

These pages are for people who work on the Shade engine itself, in Rust. If you want to make games with Shade, start with the [engine overview](../engine.md) instead.

## Pages

Read them in this order the first time.

| Page | What it covers |
| --- | --- |
| [Class inheritance](inheritance.md) | How `shade_class` works and how instances, `ClassMeta`, `IsA` and typed handles are built on it. |
| [Adding a class](adding-a-class.md) | A step-by-step walkthrough: state, properties, registration, handle, Luau methods, signals, types and the Studio icon. |
| [Scripting internals](scripting-internals.md) | `ScriptRuntime`, the scheduler, signals, `require`, the prelude and extensions. |
| [Rendering and frame order](rendering.md) | The systems `ShadeCorePlugin` runs each frame, how instances become Bevy entities, and the GUI layout engine. |
| [Testing](testing.md) | Where tests live, how to write runtime and headless Bevy tests, and how to keep test runs small. |

## The crates

The workspace lives in `crates/`. Every crate uses Rust edition 2024.

| Crate | Kind | What it is |
| --- | --- | --- |
| `shade_class` | library | Generic class inheritance: class descriptors with superclass chains, inherited and overridden properties, abstract classes, a validated registry and virtual method tables. It knows nothing about Shade and has no dependencies. |
| `shade_core` | library | Everything shared by Studio, games and servers: instances, typed class handles, enums, datatypes, the Luau runtime and scheduler, signals, networking, environment secrets, assets, the virtual file system, scenes, project files, the binary format, the Bevy render plugin and Luau type generation. |
| `shade_tween` | library | `TweenService`. It is an extension built on top of `shade_core`, and a good model for your own extensions. |
| `shade_extensions` | library | Links the bundled extensions (today only `shade_tween`) into the binaries. |
| `shade_studio` | binary | The editor, built with `bevy_egui`. |
| `shade_player` | library and binary | Runs a project as a game. The library exposes `run()`; compiled games link it. |
| `shade_server` | library and binary | The headless server. It runs `ServerScriptService` and `NetworkingService` without scenes or rendering. |

### How they depend on each other

| Crate | Shade crates it depends on |
| --- | --- |
| `shade_class` | none |
| `shade_core` | `shade_class` |
| `shade_tween` | `shade_core` |
| `shade_extensions` | `shade_core`, `shade_tween` |
| `shade_studio` | `shade_core`, `shade_extensions` |
| `shade_player` | `shade_core`, `shade_extensions` |
| `shade_server` | `shade_core`, `shade_extensions` |

`shade_core` never depends on an extension. Extensions depend on `shade_core` and register themselves when they are linked (see [Extensions](scripting-internals.md#extensions)). Studio, the player and the server pull every extension in through `shade_extensions`, which depends on each extension crate and re-exports it (`pub use shade_tween;`) so the linker keeps it.

The main outside libraries are Bevy (rendering and the app loop), mlua with the `luau`, `async` and `send` features (scripting), tokio (background work), avian3d (physics), rodio (audio), parking_lot (locks) and inventory (link-time registration). Versions are pinned in the workspace `Cargo.toml`.

### Where things live in shade_core

| Path | Contents |
| --- | --- |
| `instance/` | `Instance`, class descriptors (`classes.rs` and one file per family), typed handles, property macros (`props.rs`), `Variant`. |
| `scripting/` | `ScriptRuntime`, the scheduler, `require`, the Luau prelude and one `*_api.rs` file per Luau API area. |
| `signal.rs` | `GameBindableInput`, the signal type used by instances and Luau. |
| `extension.rs` | The `ShadeExtension` trait and `shade_extension!`. |
| `render/` | `ShadeCorePlugin` and the systems that turn instances into Bevy entities. |
| `gui/` | The GUI layout engine, GUI input and text. |
| `physics.rs` | Assemblies, welds and the avian bridge. |
| `typedefs.rs` | `luau_types!` and the `types.d.luau` generator. |
| `tasks.rs` | The shared tokio runtime: `spawn` and `spawn_blocking`. |
| `project.rs`, `scene.rs`, `binary.rs`, `pack.rs` | Project files, scene switching, the binary format and packed builds. |

## Build and run

Debug builds compile dependencies at `opt-level = 3` and Shade's own crates at `opt-level = 1`, so a debug Studio is fast enough to use.

```bash
cargo run -p shade_studio
cargo run -p shade_studio -- path/to/project
cargo run -p shade_studio -- path/to/project --play
cargo run -p shade_studio -- path/to/project --screenshot studio.png
```

With no project, Studio opens its home screen. `--play` starts a play session right away. `--screenshot` saves a PNG of the window after a few frames and then exits.

```bash
cargo run -p shade_player -- path/to/project
cargo run -p shade_server -- path/to/project --bind 0.0.0.0:7777
```

The server listens on `0.0.0.0:7777` when you leave out `--bind` (`shade_core::net::DEFAULT_PORT` is 7777).

Two examples in `shade_core` help during development:

```bash
cargo run -p shade_core --example create_sample_project
cargo run -p shade_core --example dump_types
```

`create_sample_project` writes a small project to `examples/SampleProject` under the current folder, or to the folder you pass after `--`. `dump_types` prints the generated Luau definitions to the terminal.

To check the Windows build:

```bash
cargo build --workspace --target x86_64-pc-windows-gnu
```

It is slow. Run it when you change code that touches the file system, windows or processes, or before a release.

## Run tests

Run tests per crate. Never run `cargo test --workspace`: it also builds test binaries for Studio, the player and the server, and those builds are slow.

```bash
cargo test -p shade_core -p shade_class -p shade_tween -p shade_extensions
```

Most of the time you only need the tests for the code you changed. Pass a name filter:

```bash
cargo test -p shade_core --lib layout_resolves
cargo test -p shade_core --test runtime require_runs_once
```

[Testing](testing.md) explains where tests live and how to write them.

## Project rules

Every change to the engine follows these rules.

### 1. Async safe and non-blocking

Studio, the player and the server run all game logic on one main thread. Anything that blocks it freezes the game.

- Shared engine state is `Send + Sync`. Use `Arc` and `parking_lot` locks. Do not use `Rc`, `RefCell` or thread-locals for engine state.
- Never hold an engine lock while you call into Lua, fire a signal or `.await`. Copy what you need, drop the guard, then make the call. `Instance::update_state` works this way: it releases the instance lock before it fires `Changed`.
- Only the scheduler resumes Lua. Other threads hand work back through `Scheduler::remote()`, the deferred queue or timers.
- Luau signal handlers run in new coroutines through the deferred queue, never inline.
- Disk, network and CPU-heavy work (file reads, Luau compilation, decryption, scene loads) runs on tokio or `spawn_blocking` (`shade_core::tasks::spawn` and `shade_core::tasks::spawn_blocking`). A Luau function that waits for that work yields only its own coroutine, through `wrapYielding`.

[Scripting internals](scripting-internals.md#the-scheduler) shows how these pieces fit.

### 2. No comments in code

Do not write comments in Rust, Luau or generated code. Clear names and small functions carry the meaning. Explanations belong in documentation like these pages. The type generator has a test that fails if `types.d.luau` contains `--`.

### 3. Windows and Linux

Everything must build for `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-gnu`.

- Build file system paths with `Path` and `PathBuf`, not by joining strings.
- Store project-relative paths with `/` on both systems. Setters such as `SourcePath` and `DefaultPath` already turn `\` into `/` (`normalize_source_path`, `normalize_default_path`).

### 4. Instances use class descriptors

Every instance class is a `ClassDescriptor` built on `shade_class`, with a superclass chain. Every class also gets a typed handle (`Camera`, `Script`, …) that derefs to its parent's handle. Rust code that changes several fields at once goes through `update_state`, so Luau sees the same data and `Changed` fires once per property. See [Class inheritance](inheritance.md) and [Adding a class](adding-a-class.md).

### 5. Luau types are fragments

`types.d.luau` is generated on startup. Each module adds its own part with `luau_types!(TypeSection::…, order, "…")`, next to the code it describes. Declaration files cannot use generic methods, so use a function-typed field instead (for example `GetService: GetServiceFunction`). Never `declare function require` in Shade's definitions: it replaces Luau's built-in `require` and makes every require `any`. See [Luau types](../types.md).
