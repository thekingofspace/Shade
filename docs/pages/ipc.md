# Studio IPC

While a project is open, Studio listens on a local TCP port. Other programs, such as scripts, editors or AI agents, can send it JSON requests to read and change the project, run Luau, save, and start or stop Play.

## Connecting

When a project opens, Studio listens on `127.0.0.1` with a free port and writes `.shade/ipc.json` in the project:

```json
{
  "pid": 41230,
  "port": 38211,
  "project": "/path/to/MyGame",
  "token": "3b9f0c6e1d2a4f8b9c7e5d3a1f0b2c4d6e8f0a1b3c5d7e9f1a2b4c6d8e0f1a3b"
}
```

| Field | Meaning |
| --- | --- |
| `port` | The TCP port on `127.0.0.1`. |
| `token` | A secret of 64 hex characters. Every request must carry it. |
| `pid` | Studio's process id. |
| `project` | The project folder. |

Studio makes a new port and token each time it opens the project, and deletes the file when the project closes. If Studio crashed, the file can be left behind with a dead port; connections are refused and the CLI client reports `could not reach Studio`. Only programs on the same machine can connect.

## Protocol

Each message is one JSON object on one line, ended by a newline. A connection can carry many requests. Studio answers them in order, one line each.

A request:

```json
{"id": 1, "token": "<token>", "action": "tree", "args": {"depth": 0}}
```

| Field | Meaning |
| --- | --- |
| `id` | Any JSON value. Studio copies it into the answer. |
| `token` | The token from `ipc.json`. |
| `action` | The action name. See [Actions](#actions). |
| `args` | The action's arguments. Optional; the default is `{}`. |

A successful answer:

```json
{"id": 1, "ok": true, "result": {"childCount": 18, "className": "DataModel", "name": "Game", "path": ""}}
```

A failed answer:

```json
{"id": 1, "ok": false, "error": "missing \"path\""}
```

| Error | Cause |
| --- | --- |
| `invalid JSON: ...` | The line is not JSON. This answer has no `id`. |
| `invalid token` | The token is missing or wrong. |
| `missing action` | There is no `action` string. |
| `unknown action ...; try "help"` | The action does not exist. |
| `Studio did not answer` | Studio did not handle the request within 30 seconds. |
| `Studio is closing` | Studio is shutting down. |

Studio handles requests on its main thread, during its interface frame, up to 64 per frame. If the window is less than 400 points tall, Studio skips its interface frame, so requests are not handled and fail after 30 seconds with `Studio did not answer`.

Some actions only queue work: `open_scene`, `save`, `play`, `stop`, `undo`, `redo` and `screenshot` answer with `{"queued": ...}`. Play, Stop, Undo and Redo happen in the same frame. Saving, opening a scene and screenshots finish a little later. Use `ping` or `scenes` to check the result.

## The CLI client

Studio's own binary has a client:

```bash
shade_studio ipc <project dir> <action> ['<json arguments>']
```

From the source tree:

```bash
cargo run -p shade_studio -- ipc MyGame ping
cargo run -p shade_studio -- ipc MyGame get '{"path": "Workspace.Level.Baseplate", "property": "Size"}'
```

It reads `.shade/ipc.json`, sends one request, and prints the result as indented JSON.

| Exit code | Meaning |
| --- | --- |
| 0 | Success. The result is on standard output. |
| 1 | Failure. The error is on standard error. |
| 2 | Wrong usage. It prints the usage and the action names. |

If Studio is not running on that project, the error says so: `.shade/ipc.json: ... (is Studio open on this project?)`.

### From another program

Any language with TCP sockets can talk to Studio. In Python:

```python
import json
import socket
from pathlib import Path

info = json.loads(Path("MyGame/.shade/ipc.json").read_text())
with socket.create_connection(("127.0.0.1", info["port"])) as connection:
    stream = connection.makefile("rw", encoding="utf-8")
    request = {"id": 1, "token": info["token"], "action": "ping", "args": {}}
    stream.write(json.dumps(request) + "\n")
    stream.flush()
    print(json.loads(stream.readline()))
```

## Instance paths

Many actions take an instance path.

- A path is a string of names joined by dots, such as `"Workspace.Baseplate"`. Use an array of names, such as `["Workspace", "My.Part"]`, when a name contains a dot.
- An empty string, `null` or a missing path means the root of the open scene.
- A leading `game.` is ignored.
- A path starting with `Shared` points into the Shared tree, one starting with `Server` into the Server tree, and one starting with `Custom` into the Custom tree (the [`service custom`](shade-script.md#services-in-the-custom-panel) services, such as `"Custom.Players.Teams"`).
- Otherwise the first name is looked up in the scene, then the Shared tree, then the Server tree, then the Custom tree. So `"GameModuleService.Greeter"`, `"ServerScriptService.Boot"` and `"Players.Teams"` work too.
- Each name matches a child's `Name`. If no child has that name, it matches a child's class name instead.

Paths in answers are built the same way: names joined by dots, the scene root as `""`, and `Shared.`, `Server.` or `Custom.` in front of instances in those trees.

During Play, the scene is the running client game and `Server` is the running local server. The Shared and Custom services are part of the client game then, so their paths have no `Shared.` or `Custom.` prefix (a `service custom server` service is under `Server.`).

## Values

`get` and `set` use these JSON forms:

| Type | JSON |
| --- | --- |
| Bool, Number, String | the JSON value |
| Enum | the item name, such as `"Scriptable"` |
| Asset | the path relative to `assets/`, or `""` for none. When setting, `null` also clears it. |
| Vector3 | `[x, y, z]`, or `{"x": 1, "y": 2, "z": 3}` when setting |
| Color3 | `[r, g, b]` with 0 to 1 values, or a hex string such as `"#ff8800"` or `"#f80"` when setting |
| CFrame | 12 numbers `[x, y, z, R00, R01, R02, R10, R11, R12, R20, R21, R22]`. When setting, also `[x, y, z]` for a position only, or `{"position": [x, y, z], "rotation": [rx, ry, rz]}` with rotation in degrees (applied in Y, X, Z order) |
| Vector2 | `[x, y]` |
| UDim | `[scale, offset]` |
| UDim2 | `[xScale, xOffset, yScale, yOffset]` |
| Rect | `[minX, minY, maxX, maxY]` |
| ColorSequence | `[[time, r, g, b], ...]` |
| NumberSequence | `[[time, value, envelope], ...]`. When setting, the envelope can be left out. |
| Instance reference | an instance path, or `null` |
| UUID | a string. UUID properties are read-only. |
| nil | `null` |

`set` also accepts the tagged form used in scene files, such as `{"type": "Vector3", "value": [0, 10, 0]}`. In that form an instance reference is a UUID from the open scene. See [Project files](project-files.md#scene-shared-server-and-custom-files).

## Actions

`help` returns this list with a short usage line for each action.

| Action | Arguments | Result |
| --- | --- | --- |
| [`ping`](#ping) | none | Studio version, project, scene, play and dirty state, process id, loaded extensions, compile progress |
| [`help`](#help) | none | Every action and its arguments |
| [`scenes`](#scenes) | none | Scene names, the current scene and the start scene |
| [`open_scene`](#open-scene) | `name` | Switches the edited scene |
| [`save`](#save-play-stop-undo-redo) | none | Saves |
| [`play`](#save-play-stop-undo-redo) | none | Starts Play |
| [`stop`](#save-play-stop-undo-redo) | none | Stops Play |
| [`undo`](#save-play-stop-undo-redo) | none | Undoes the last edit |
| [`redo`](#save-play-stop-undo-redo) | none | Redoes the last undone edit |
| [`tree`](#tree) | `path?`, `depth?` | The instance tree |
| [`find`](#find) | `name?`, `className?`, `under?`, `limit?` | Matching instance paths |
| [`get`](#get) | `path`, `property?` | One property, or all of them |
| [`set`](#set) | `path`, `property`, `value` | Sets a property |
| [`create`](#create) | `className`, `parent?`, `name?`, `properties?` | Path of the new instance |
| [`delete`](#delete) | `path` | Removes an instance |
| [`rename`](#rename) | `path`, `name` | Renames an instance |
| [`move`](#move) | `path`, `parent` | Reparents an instance |
| [`select`](#select) | `paths` | Replaces the selection |
| [`selection`](#selection) | none | Selected instance paths |
| [`output`](#output) | `limit?` | Recent Output lines |
| [`classes`](#classes) | none | Creatable class names |
| [`sourcemap`](#sourcemap) | none | Rewrites `sourcemap.json` |
| [`run`](#run) | `source`, `target?` | Runs Luau like the command bar |
| [`screenshot`](#screenshot) | `path`, `viewport` | Saves a PNG of the Studio window or only the 3D viewport |
| [`open_window`](#open-window) | `name`, `tab` | Opens a Studio window |
| [`import_model`](#import-model) | `file` | Imports a `.ssmf`, `.rbxm`, `.rbxmx`, `.rbxl` or `.rbxlx` file |
| [`export_model`](#export-model) | `paths`, `file` | Exports instances to `.ssmf`, `.rbxm` or `.rbxmx` |
| [`export_sar`](#export-sar) | `path`, `file` | Exports a SarFolder as a `.sar` mod archive |
| [`reload_extensions`](#reload-extensions) | `force?` | Rebuilds Studio with `extensions/` and restarts into it |
| [`compile`](#compile) | none | Starts a compile in the background |
| [`compile_cancel`](#compile-cancel) | none | Cancels the running compile |
| [`packages_list`](#packages-list) | `refresh?` | Packages in the index, with installed version and local changes |
| [`packages_install`](#packages-install) | `name`, `version?`, `overwrite?`, `prompt?` | Installs or updates a package into `extensions/<name>` |
| [`packages_remove`](#packages-remove) | `name` | Removes an installed package |

Edits made through IPC are recorded in Studio's undo history and mark the project as unsaved, just like edits in the interface. During Play they change the running game only, are not undoable, and are not saved.

### ping

Reports Studio's state.

```bash
shade_studio ipc MyGame ping
```

```json
{
  "compile": { "phase": "idle", "running": false },
  "dirty": false,
  "extensions": { "fingerprint": "5f1c0e9a7b2d4c11", "linked": ["radar"], "phase": "idle" },
  "file_sync": { "pending": 0 },
  "pid": 41873,
  "playing": false,
  "project": "MyGame",
  "root": "/path/to/MyGame",
  "scene": "Main",
  "studio": "0.1.0"
}
```

`dirty` is true when there are unsaved changes. `studio` is the Studio version. `compile` describes the last compile, see [`compile`](#compile). `file_sync.pending` counts project files changed by other programs during Play that Studio applies when Play stops (see [Editing project files outside Studio](studio.md#editing-project-files-outside-studio)). `pid` is Studio's process id, which changes when [`reload_extensions`](#reload-extensions) restarts Studio. `extensions.linked` lists the extension crates this Studio was built with, `fingerprint` is the hash of their sources it was built from (`null` for the Studio you downloaded), and `phase` is `idle`, `building …` (seconds and cargo progress), `built, …` (waiting for Play to stop) or `restarting …`.

### help

Returns an object that maps each action name to its usage line.

```bash
shade_studio ipc MyGame help
```

```json
{
  "classes": "{} -> creatable class names",
  "create": "{ className, parent?, name?, properties? } -> path of the new instance",
  "delete": "{ path } -> removes the instance"
}
```

(Shortened here. The real answer lists every action.)

### scenes

Lists the project's scenes.

```bash
shade_studio ipc MyGame scenes
```

```json
{
  "current": "Main",
  "scenes": ["Lobby", "Main"],
  "start": "Main"
}
```

### open_scene

Switches the edited scene.

| Argument | Type | Meaning |
| --- | --- | --- |
| `name` | string | The scene to open. It must exist. |

```bash
shade_studio ipc MyGame open_scene '{"name": "Lobby"}'
```

```json
{ "queued": "open Lobby" }
```

The scene loads in the background. If there are unsaved changes, Studio shows its "Unsaved changes" dialog first, and the switch waits for an answer there. Opening a scene does nothing during Play. Check `scenes` or `ping` to see when it is done.

### save, play, stop, undo, redo

These take no arguments and do the same as the Studio buttons.

| Action | What it does |
| --- | --- |
| `save` | Saves the scene, Shared, Server and FileStorage, and moves script files. |
| `play` | Starts Play. Does nothing if already playing. |
| `stop` | Stops Play. Does nothing if not playing. |
| `undo` | Undoes the last edit. |
| `redo` | Redoes the last undone edit. |

```bash
shade_studio ipc MyGame play
```

```json
{ "queued": "play" }
```

### tree

Returns part of the instance tree.

| Argument | Type | Default | Meaning |
| --- | --- | --- | --- |
| `path` | path | the scene root | Where to start. |
| `depth` | number | 4 | How many levels of children to include. |

Each node has `name`, `className`, `path` and `children`. A node at the depth limit has `childCount` instead of `children`. Nodes without children have neither.

```bash
shade_studio ipc MyGame tree '{"path": "Workspace", "depth": 1}'
```

```json
{
  "children": [
    { "className": "Camera", "name": "Camera", "path": "Workspace.Camera" },
    { "childCount": 17, "className": "Folder", "name": "Level", "path": "Workspace.Level" },
    { "childCount": 4, "className": "Model", "name": "Dummy", "path": "Workspace.Dummy" }
  ],
  "className": "Workspace",
  "name": "Workspace",
  "path": "Workspace"
}
```

### find

Searches for instances.

| Argument | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | any | Exact `Name` to match. |
| `className` | string | any | Class to match. Subclasses match too, like `IsA`. |
| `under` | path | the scene root | Where to search. Searching from the scene root also searches the Shared and Server trees. |
| `limit` | number | 200 | Most paths to return. |

```bash
shade_studio ipc MyGame find '{"className": "BaseScript"}'
```

```json
["GameScriptService.Main", "Shared.GameModuleService.Greeter", "Server.ServerScriptService.Server"]
```

### get

Reads properties.

| Argument | Type | Meaning |
| --- | --- | --- |
| `path` | path | The instance. |
| `property` | string | Optional. The property to read. |

With `property`, the result is that value. Without it, the result is an object with every property of the instance. Values use the forms in [Values](#values).

```bash
shade_studio ipc MyGame get '{"path": "Workspace.Level.Baseplate", "property": "Position"}'
```

```json
[0, -0.5, 0]
```

### set

Sets one property.

| Argument | Type | Meaning |
| --- | --- | --- |
| `path` | path | The instance. |
| `property` | string | The property name. |
| `value` | JSON | The new value, in a form from [Values](#values). |

The result is the property's value after the change. Read-only properties fail with `<name> is read-only`. Each change is one undo step. Changing `DefaultPath` moves the affected script files.

```bash
shade_studio ipc MyGame set '{"path": "Workspace.Level.Baseplate", "property": "Color", "value": "#3a7d44"}'
```

```json
[0.22745098, 0.49019608, 0.26666668]
```

### create

Creates an instance.

| Argument | Type | Meaning |
| --- | --- | --- |
| `className` | string | The class to create. |
| `parent` | path | Optional. Where to put it. |
| `name` | string | Optional. Its name. |
| `properties` | object | Optional. Property names and values to set after it is created. |

Without `parent`, Studio picks the same default as the Insert menu: GameScriptService for a Script, GameModuleService for a ModuleScript, the Skybox or LightingService for classes that belong there, and Workspace for everything else. A class that needs a specific parent, such as a PointLight, fails without a valid `parent`. A new Script or ModuleScript gets its file from a template.

The result is the new instance's path. Creating it is one undo step, and each property in `properties` is one more. Creating does not change Studio's selection or expand anything in the Explorer.

```bash
shade_studio ipc MyGame create '{"className": "Part", "name": "Crate", "properties": {"Position": [0, 5, 0], "Anchored": true}}'
```

```json
"Workspace.Crate"
```

### delete

Removes an instance by setting its `Parent` to nil, so undo can bring it back. Services and tree roots cannot be deleted. Script files of removed scripts move to `.shade/trash/`.

| Argument | Type | Meaning |
| --- | --- | --- |
| `path` | path | The instance. |

```bash
shade_studio ipc MyGame delete '{"path": "Workspace.Crate"}'
```

```json
{ "deleted": "Workspace.Crate" }
```

### rename

Renames an instance. If it is a script, or holds scripts, Studio renames the files too.

| Argument | Type | Meaning |
| --- | --- | --- |
| `path` | path | The instance. |
| `name` | string | The new name. |

The result is the new path.

```bash
shade_studio ipc MyGame rename '{"path": "Workspace.Crate", "name": "Box"}'
```

```json
"Workspace.Box"
```

### move

Moves an instance to a new parent. The move is one undo step.

| Argument | Type | Meaning |
| --- | --- | --- |
| `path` | path | The instance. |
| `parent` | path | The new parent. |

The result is the new path.

```bash
shade_studio ipc MyGame move '{"path": "Workspace.Box", "parent": "Workspace.Level"}'
```

```json
"Workspace.Level.Box"
```

### select

Replaces Studio's selection and scrolls the Explorer to the last instance.

| Argument | Type | Meaning |
| --- | --- | --- |
| `paths` | array of paths | The instances to select. An empty array clears the selection. |

The result is the selected paths.

```bash
shade_studio ipc MyGame select '{"paths": ["Workspace.Level.Baseplate", "Workspace.Dummy"]}'
```

```json
["Workspace.Level.Baseplate", "Workspace.Dummy"]
```

### selection

Returns the selected instance paths.

```bash
shade_studio ipc MyGame selection
```

```json
["Workspace.Level.Baseplate", "Workspace.Dummy"]
```

### output

Returns the most recent lines of the Output panel, oldest first.

| Argument | Type | Default | Meaning |
| --- | --- | --- | --- |
| `limit` | number | 100 | Most lines to return. |

`level` is `Info`, `Warning` or `Error`. `message` is the line's plain text, without rich text tags; a printed table appears in its one-line form. `source` is where the line came from: `Studio`, `Client`, `Server`, `Command`, `Worker`, `Compile` or `Plugin <name>`. `time` is milliseconds since the Unix epoch. `location` (`Chunk:line`) is present when a script line wrote it or the message starts with one.

```bash
shade_studio ipc MyGame output '{"limit": 2}'
```

```json
[
  { "level": "Info", "message": "Playing scene Main", "source": "Studio", "time": 1764501234567 },
  { "level": "Info", "message": "Hello from Main!", "source": "Client", "time": 1764501234601, "location": "Workspace.Main:1" }
]
```

### classes

Returns the names of every class that can be created, sorted.

```bash
shade_studio ipc MyGame classes
```

```json
["Animation", "AnimationController", "Animator", "Atmosphere"]
```

(Shortened here.)

### sourcemap

Writes `sourcemap.json` now, even if nothing changed. The result is the file's path.

```bash
shade_studio ipc MyGame sourcemap
```

```json
{ "path": "/path/to/MyGame/sourcemap.json" }
```

### run

Runs Luau the same way as the [command bar](studio.md#output-and-the-command-bar).

| Argument | Type | Default | Meaning |
| --- | --- | --- | --- |
| `source` | string | | The code to run. |
| `target` | string | `scene` | `scene`, `shared`, `server`, `custom` or `client`. |

While editing, `scene` and `client` run against the open scene, `shared` against the Shared tree, `server` against the Server tree and `custom` against the Custom tree. Studio records the changes as one undo step. During Play, `scene`, `client`, `shared` and `custom` run in the playing client, and `server` in the local server.

The result says the code was started and whether the project now has unsaved changes. What the code prints goes to the Output panel. Read it with `output`.

```bash
shade_studio ipc MyGame run '{"source": "workspace.Level.Baseplate.Transparency = 0.5 print(workspace.Level.Baseplate.Transparency)"}'
```

```json
{ "dirty": true, "ran": true }
```

### screenshot

Saves a PNG of the whole Studio window, or only the 3D viewport.

| Argument | Type | Meaning |
| --- | --- | --- |
| `path` | string | Where to save the PNG. Use an absolute path; a relative path is relative to Studio's working folder. |
| `viewport` | boolean | Optional. `true` crops the PNG to the 3D viewport, without Studio's panels. |

The file is written a frame or two later. The viewport shows `Workspace.CurrentCamera`, in edit mode as well as during Play, so to frame a shot, set the camera first:

```bash
shade_studio ipc MyGame run '{"source": "workspace.CurrentCamera.CFrame = CFrame.lookAt(Vector3.new(30, 20, 30), Vector3.zero)"}'
shade_studio ipc MyGame screenshot '{"path": "/tmp/view.png", "viewport": true}'
```

```json
{ "queued": "/tmp/view.png", "viewport": true }
```

### import_model

Imports a Shade model (`.ssmf`) or a Roblox model or place (`.rbxm`, `.rbxmx`, `.rbxl`, `.rbxlx`), like the Import button. The file is read and converted in the background; the instances then land in the scene as one undo step, are selected, and the report window opens. When it finishes, the Output gets an `Imported ...` line, or `Import failed: ...` (read it with [`output`](#output)). See [Importing and exporting models](models.md).

| Argument | Type | Meaning |
| --- | --- | --- |
| `file` | string | Absolute path of the file to import. |

```bash
shade_studio ipc MyGame import_model '{"file": "/home/me/Downloads/Car.rbxm"}'
```

```json
{ "queued": "/home/me/Downloads/Car.rbxm" }
```

### export_model

Exports instances like the Export button. The extension picks the format: `.ssmf` includes the scripts and every asset the instances use; `.rbxm` and `.rbxmx` write a Roblox model. The file is written in the background. When it is done, the Output gets an `Exported ...` line with the counts and size, or `Export failed: ...` (read it with [`output`](#output)).

| Argument | Type | Meaning |
| --- | --- | --- |
| `paths` | array of strings | Instance paths to export. Services can't be exported. |
| `file` | string | Absolute path of the file to write. |

```bash
shade_studio ipc MyGame export_model '{"paths": ["Workspace.Car"], "file": "/tmp/Car.ssmf"}'
```

### export_sar

Exports a [SarFolder](api/classes/SarFolder.md) as a SAR mod archive, like **Export as SAR…** in the Explorer: the folder, its scripts' sources and every asset file it uses (see [Mods](mods.md#exporting)). The file is written in the background. When it is done, the Output gets an `Exported <Name> as a SAR: ...` line with the counts and size, or `Export failed: ...` (for example when `EntryPoint` is empty). Warnings, such as properties that point outside the folder, go to the report window.

| Argument | Type | Meaning |
| --- | --- | --- |
| `path` | string | Instance path of the SarFolder |
| `file` | string | The `.sar` file to write |

```bash
shade_studio ipc MyGame export_sar '{"path": "Workspace.Lanterns", "file": "/tmp/Lanterns.sar"}'
```

### open_window

Opens a Studio window.

| Argument | Type | Meaning |
| --- | --- | --- |
| `name` | string | `collision_groups`, `settings`, `support` (the Support Shade note) or `packages`. |
| `tab` | string | Optional, for `settings`: `studio`, `project`, `compile`, `environment` or `plugins`. |

```bash
shade_studio ipc MyGame open_window '{"name": "collision_groups"}'
shade_studio ipc MyGame open_window '{"name": "settings", "tab": "project"}'
```

```json
{ "opened": "collision_groups" }
```

### reload_extensions

Does what **Project > Reload Extensions** does: builds a Studio that links every crate in `extensions/` in the background, then restarts into it, keeping unsaved edits, the camera, the selection and the layout. See [Reloading extensions in Studio](extensions.md#reloading-extensions-in-studio).

| Argument | Type | Meaning |
| --- | --- | --- |
| `force` | bool | Optional. Build and restart even when no extension source changed. |

```bash
shade_studio ipc MyGame reload_extensions
```

```json
{ "force": false, "message": "building in the background; Studio restarts when the build succeeds (watch the Output)", "pid": 41873, "queued": "reload_extensions" }
```

The answer comes back at once. The build's progress, its errors, and an "unchanged" note go to the Output (read them with [`output`](#output)). It fails when Play is running or a reload is already under way. While the new Studio starts, the old one answers only read-only actions such as `ping`, `tree`, `get` and `output`. The new Studio writes a fresh `.shade/ipc.json`, so the CLI client talks to it as soon as `ping` shows a new `pid`.

### compile

Does what the **Compile** button does: saves, then builds the project with Settings > Compile in the background and opens the Compile window. It fails during Play or while another compile runs.

```bash
shade_studio ipc MyGame compile
```

```json
{ "queued": "compile" }
```

Watch it with `ping`. While it runs, `compile` looks like this:

```json
{
  "crate": "shade_core, bevy_pbr",
  "detail": "Linux executables (release)",
  "elapsed": 84.2,
  "errors": 0,
  "folders": [],
  "fraction": 0.41,
  "message": null,
  "phase": "building",
  "progress": [212, 431],
  "running": true,
  "step": 2,
  "steps": 3,
  "warnings": 1
}
```

`phase` is `preparing`, `building`, `packaging`, then `finished`, `failed` or `cancelled` (`idle` before the first compile). `progress` is cargo's crate count for the current build and `fraction` the share of the whole compile (`null` while it can't be measured). `step` counts the build and packaging steps out of `steps`. When the compile ends, `folders` lists the built folders, or `message` holds the error. Errors and warnings also go to the Output with their `file:line`.

### compile_cancel

Cancels the running compile, like **Cancel** in the Compile window. Studio stops cargo and every process it started, and keeps the previous build output: new builds are written to a hidden `.<Name>.partial` folder and only replace the old one when they are complete.

```bash
shade_studio ipc MyGame compile_cancel
```

```json
{ "cancelling": true }
```

It fails when no compile is running. `ping` shows `"phase": "cancelled"` once everything has stopped, usually within a second and at most a few seconds later.

### packages_list

Lists the packages in the [package index](packages.md) the Packages window uses, together with what this project has installed. It answers once the index is loaded, so the first call may take a moment.

| Argument | Type | Meaning |
| --- | --- | --- |
| `refresh` | bool | Optional. Download the index again instead of answering from the copy Studio already has. |

```bash
shade_studio ipc MyGame packages_list
```

```json
{
  "source": "https://raw.githubusercontent.com/thekingofspace/Shade/HEAD/packages",
  "origin": "default",
  "stale": null,
  "error": null,
  "shade": "0.2.2",
  "packages": [
    {
      "name": "discord-presence",
      "display_name": "Discord Rich Presence",
      "latest": "0.1.0",
      "versions": ["0.1.0"],
      "installed": "0.1.0",
      "update": false,
      "modified": [],
      "missing": [],
      "compatible": true,
      "incompatibility": null,
      "folder": "extensions/discord-presence"
    }
  ],
  "unindexed": []
}
```

`origin` says where the index address came from (`default`, `Studio setting` or `SHADE_PACKAGES_INDEX`). `stale` holds the network error when Studio couldn't reach the index and answered from its cache. `modified` and `missing` list package files that differ from what was installed. `unindexed` lists installed packages the index no longer has.

### packages_install

Downloads a package version, checks every file's size and SHA-256 against the index, and installs it into `extensions/<name>`, like **Install** or **Update** in the Packages window. The answer comes when the install has finished (or failed). It doesn't rebuild Studio: call [`reload_extensions`](#reload-extensions) afterwards.

| Argument | Type | Meaning |
| --- | --- | --- |
| `name` | string | The package name, for example `discord-presence`. |
| `version` | string | Optional. A version from the index's list. The latest by default. |
| `overwrite` | bool | Optional. Replace package files you changed, or an `extensions/<name>` folder that wasn't installed from the index. Without it, those cases fail and nothing changes. The old folder always moves to `.shade/trash/packages/`. |
| `prompt` | bool | Optional. Open the Packages window with the install confirmation instead of installing, and answer at once with `{"prompted": name}`. Use it when a person should confirm. |

IPC installs don't show the one-time trust confirmation: the caller has the project's IPC token, so it already runs with your permissions.

```bash
shade_studio ipc MyGame packages_install '{"name": "discord-presence"}'
```

```json
{ "folder": "extensions/discord-presence", "kept": [], "name": "discord-presence", "next": "run reload_extensions to build the package into Studio", "previous": null, "trashed": null, "version": "0.1.0" }
```

`previous` is the version that was installed before, `trashed` where the old folder went, and `kept` the files you had added to the package folder, which carry over to the new version. Errors are clear messages: an unknown package or version, an incompatible Shade version or platform, a network failure, a checksum mismatch ("failed its checksum … nothing was installed"), local changes without `overwrite`, or another package operation that is still running.

### packages_remove

Moves `extensions/<name>` to `.shade/trash/packages/<time>/` and drops it from `extensions/packages.lock.json`. Only packages installed from the index can be removed this way.

```bash
shade_studio ipc MyGame packages_remove '{"name": "discord-presence"}'
```

```json
{ "name": "discord-presence", "next": "run reload_extensions to rebuild Studio without it", "trashed": "/home/me/MyGame/.shade/trash/packages/1765102345123/discord-presence", "version": "0.1.0" }
```
