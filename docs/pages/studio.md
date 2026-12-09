# Studio

Shade Studio is the editor. This page walks through its window, panels, tools and editors, and lists its keyboard shortcuts.

## The window

| Area | Position | What it does |
| --- | --- | --- |
| Menu bar | top | File, Edit, View, Insert, Project and Help menus. |
| Ribbon | below the menu bar | Tabs with tool buttons. The right side shows the mode (Editing, Playing or Compiling), the open scene and the last status message. |
| Assets | left | Scenes, the `assets/` folder, scripts and extensions. |
| Explorer | right, top | The instance trees. |
| Properties | right, bottom | Properties and attributes of the selected instance. |
| Output | bottom | Log messages and the command bar. |
| Viewport | centre | The 3D view of the scene and its GUI. |

The window title shows the project, the scene, a `*` when there are unsaved changes, and `[Playing]` during Play.

Use the **View** menu to show or hide the Assets, Explorer, Properties and Output panels. Drag panel edges to resize them. Studio remembers the sizes. **Settings > Studio > Reset panel layout** restores the defaults.

### Menus

| Menu | Items |
| --- | --- |
| File | New Project…, Open Project…, Close Project, Save, New Scene…, Settings…, Compile, Open Project Folder, Exit |
| Edit | Undo, Redo, Rename, Duplicate, Delete |
| View | Asset Browser, Explorer, Properties, Output |
| Insert | The insert menu (see [Inserting objects](#inserting-objects)) |
| Project | New Class…, New Trait…, New Enum…, New Extension…, Reload Extensions (Ctrl+Shift+R), Rebuild and Reload Extensions, Open Extensions Folder, Open Build Folder. See [Reloading extensions](extensions.md#reloading-extensions-in-studio). |
| Help | About Shade Studio, Support Shade on Patreon, Check for Updates…, Release Notes (after a check) |

## Ribbon tabs

### Home

| Button | What it does |
| --- | --- |
| Play | Starts a play session (F5). During Play, clicking or dragging in the viewport goes to the game and never selects parts; select through the Explorer instead. |
| Stop | Stops it (Shift+F5). |
| Save | Saves the scene, Shared, Server, Custom and FileStorage (Ctrl+S). |
| Compile | Builds for the platforms chosen in Settings > Compile and opens the [Compile window](#compiling). While a compile runs the button reads **Building…** and shows the window again. |
| Compile To… | Builds for Windows, Linux, or both, without changing the settings. |
| Settings | Opens the Settings window. |
| Select, Move, Scale, Rotate | Modelling tools (Ctrl+1 to Ctrl+4). |
| Duplicate | Duplicates the selection (Ctrl+D). |
| Delete | Deletes the selection (Del). |
| Freecam / Scriptable | Switches the current camera's `CameraType`. |

Compile is disabled during Play. See [Building games](building.md).

### Compiling

**Compile** saves, then opens the Compile window over the viewport. It shows:

- the game name, what is happening now (for example `Linux executables (release) · step 2 of 3`) and the elapsed time;
- three stages, **Prepare** (the generated build crate and runtime files), **Build** (cargo) and **Package** (scripts, scenes and assets packed into the game data, `data.shadepak` and `paks/`, executables and runtime files copied), each marked done as it finishes;
- a progress bar driven by cargo's own `Building [...] n/m` count, with the crates being compiled below it;
- the number of errors and warnings, and a list of them. Click a `file:line` link to open it in the editor set in Output > Options. The same messages go to the Output with clickable locations, as before. Warnings are shown for your extension crates only, not for the engine.

**Cancel** stops cargo and every process it started (Linux: cargo runs in its own process group, which gets SIGINT, then SIGKILL after 3 seconds; Windows: `taskkill /T /F`). Builds are written to a hidden `.<Name>.partial` folder next to the output folder and moved into place only when complete, so a cancelled or failed compile leaves the previous build exactly as it was and no half-written folder behind. **Hide** keeps the compile running in the background. When it ends, the window shows the built folders (click one to open it), the error if it failed, **Open Build Folder**, **Compile Again** and **Close**.

### Modelling

| Control | What it does |
| --- | --- |
| Select, Move, Scale, Rotate | The tools. |
| Move snap | Snap moves and resizes to a step in studs. On, 1 stud by default. |
| Rotate snap | Snap rotations to a step in degrees. On, 15 degrees by default. |
| Snap to Parts | Moved parts line up flush with nearby part faces. On by default. |
| World / Local | Handle orientation. Ctrl+L toggles it. |
| Edit Pivot | Move and rotate the Pivot instead of the part. |
| Reset Pivot | Puts the Pivot back at the part centre. |
| Union | Combines two or more selected parts into one Union. |
| Separate | Splits the selected Unions back into parts. |
| Animate | Opens the [animation editor](#animation-editor) for the selected Model. |
| Collision Groups | Opens the [Collision Groups window](#collision-groups). |

### Plugins and plugin tabs

The **Plugins** tab has **Reload** (unload every plugin and load the plugins folder again) and **Folder** (open `plugins/`), then an **Extensions** group with **Reload** ([rebuild Studio with the project's extensions and restart into it](extensions.md#reloading-extensions-in-studio)) and **Folder** (open `extensions/`). Plugin toolbars appear next to them. A plugin can also add its own ribbon tab, which shows after Plugins. See [Studio plugins](plugins.md).

## Viewport

### Camera

The camera hint at the bottom left of the viewport shows the current mode.

- **Freecam**: hold the right mouse button to look. W, A, S, D move. Q and E go down and up. Hold Shift to move four times faster. The mouse wheel moves forward and back. Shift and the mouse wheel change the move speed (16 studs per second at the start).
- **Scriptable**: the camera is locked. Scripts move it.

### Selecting

- Click a part to select it. Ctrl+click or Shift+click adds or removes it.
- Click empty space to clear the selection.
- Drag from empty space to box select. Hold Ctrl or Shift to add to the selection.
- Parts with `Locked` on cannot be picked.
- The Bones of a selected rig, and of the rig open in the animation editor, are drawn as points. Click one to select the Bone.

Selected parts get a blue outline. Selected Models get a box around their bounds.

### Moving parts

- Drag a part to move it. It follows the surface under the mouse.
- The **Move** tool shows arrows along each axis.
- The **Scale** tool shows resize handles. Hold Ctrl to grow both sides at once.
- The **Rotate** tool shows rings.
- Snapping uses the steps on the Modelling tab.
- With **Edit Pivot** on, the handles move the Pivot. A white dot marks it.

The status line shows the amount while you drag. Each drag is one undo step.

### Editing GUI in the viewport

GUI objects can be edited right in the viewport while you are not playing.

- Click a GUI object to select it. Only visible objects can be picked: those with a visible background, a TextLabel with text, an ImageLabel with an image, or a ViewportFrame.
- Drag the selected object to move it.
- Drag one of the 8 handles on its edges and corners to resize it. The opposite edge or corner stays in place on screen, also for a rotated object or one inside a rotated parent: the handles follow the rotation, the mouse is measured along the object's own axes, and Studio adjusts `Position` for the `AnchorPoint` and for the rotation, which turns around the object's center.
- Drag the round arrow handle above the top edge to rotate it around its center. Hold Shift to snap `Rotation` to 15° steps.
- Hold Ctrl while dragging to move or resize in steps of 8 px.
- Press the arrow keys to nudge it by 1 px, or 10 px with Shift.

A size or position that only uses scale stays in scale. Otherwise Studio changes the offset. Offsets are measured the way layout resolves them: inside the parent's UIPadding and scaled by every UIScale above, so a drag under a UIScale of 2 changes the offset by half the pixels moved. Each drag, resize or rotation is one undo step. Objects inside a plugin's PluginGUI cannot be edited this way. See [GUI](api/gui.md).

## Explorer

The Explorer shows these sections:

- the open scene (named after it), with its services;
- **Shared**, with GameModuleService;
- **Server**, with ServerScriptService and the server's own GameStorage;
- **Custom**, only when the project has [`service custom`](shade-script.md#services-in-the-custom-panel) services: one row per service, with whatever you put inside it.

Hidden services, such as RunService and NetworkingService, are not shown. Scripts reach them with `game:GetService`. The parts inside a Union are not shown either.

A Custom service works like the other services in the Explorer: select it, edit its properties, insert children with **+** or **Insert Object**, drag instances in and out, rename, duplicate and delete its children, with undo and redo. It is saved in `custom.shadecustom`. The service row itself can't be renamed or deleted, because the class's `.class` file creates it; pressing Delete or F2 on it writes the reason to the Output. Deleting the `.class` file removes the service with its children in one undo step. During Play the section shows the running copies: the client's, plus the server's for `service custom server` services.

| Action | How |
| --- | --- |
| Select | Click a row. |
| Add or remove from the selection | Ctrl+click. |
| Select a range | Shift+click. |
| Move the selection | Arrow Up and Down. Shift extends the selection. |
| Expand or collapse | Arrow Right and Left. Left on a row that is already collapsed, or has no children, jumps to its parent. |
| Insert a child | Hover the row and press **+**. |
| Reparent | Drag rows onto a new parent. Services cannot be moved. |
| Open a script file | Double-click the script. |
| Rename | Double-click the row (scripts open their file instead), F2 or Ctrl+R, then Enter to confirm or Esc to cancel. |

The right-click menu has **Insert Object**, **Rename**, **Duplicate**, **Delete**, **Export as Model** (writes `assets/<Name>.shademodel`), **Export as SAR…** for a SarFolder (writes a `.sar` mod archive; see [Mods](mods.md)), **Open Source File** for scripts, and **Copy UUID**.

Scripts open in your system's default program for `.luau` files. Studio has no built-in script editor.

### Inserting objects

The insert menu opens from **Insert** in the menu bar, from **+** on an Explorer row, or from **Insert Object** in the right-click menu.

- Type to filter by class name or category. Arrow Up and Down move the highlight. Enter inserts.
- The new object goes into the selected instance, or the row you pressed **+** on.
- Classes that need a certain parent are greyed out until a matching instance is selected. Hover one to see what it needs. Classes that belong in the Skybox or LightingService go there on their own.
- Without a usable parent, a Script goes into GameScriptService, a ModuleScript into GameModuleService, and anything else into Workspace.
- New parts appear 12 studs in front of the camera.
- New scripts get a file from a template right away.
- Inserting does not change the selection and does not expand the parent in the Explorer, so you can insert several objects into the same parent in a row. This holds for the Insert menu, the **+** button, **Insert Object**, inserting a model from the Assets panel and IPC `create`.

### Child order

Children keep the order they have in the saved files: loading a scene, Shared or Server file, saving it again and restarting Studio never reorders anything, and saving a tree you just loaded writes the same bytes (the root keeps its saved UUID too). Undo and redo put an instance back at the position it had, so undoing a delete or a move no longer sends it to the end of its parent.

## Editing project files outside Studio

Studio watches the files of the open trees and applies changes made by other programs (a text editor, a script, `git checkout`) to the edit trees while it is open:

- `scenes/<Scene>.shadescene` of the open scene, `shared.shadeshared`, `server.shadeserver` and `custom.shadecustom`;
- the FileStorage models in `assets/*.shademodel`: a changed file updates its model, a new file adds a model to FileStorage, a deleted file removes it.

Every 0.75 seconds a background thread checks the size and modification time of these files. A file is read only after it has stayed the same for one more check, so a burst of writes is applied once. Reading, hashing and parsing happen off the main thread.

Studio's own saves never cause a reload: before it writes a file, Studio remembers a hash of the bytes, and a file whose content matches what Studio wrote is only taken as the new reference.

The change is merged, not reloaded from scratch:

- Studio keeps the last version of each file it saved or loaded and works out what the other program changed relative to it. Only those changes are applied to the open tree, instance by instance, matched by UUID. Instances keep their identity, so the selection, the Explorer's expanded rows and references to them survive.
- Changes made in Studio that are not saved yet are kept when the file did not touch the same thing. When both sides changed the same property, name or parent, the file wins and the Output gets a warning for each conflict. An instance deleted in Studio but changed in the file stays deleted, with a warning.
- The whole change is one undo step named `external change to <file>`. Ctrl+Z restores the tree as it was before the file changed.
- If the tree had no unsaved changes and nothing conflicted, it stays marked as saved, because it now matches the file. Otherwise it is marked as unsaved.
- Scripts removed by the file have their source files moved to `.shade/trash/`, like deleting them in Studio, and undo brings them back.

If a file can't be parsed, the Output shows the error with a clickable line number and the open tree is left alone; the next valid version is merged as usual. If the scene, Shared or Server file is deleted, Studio keeps the open tree, warns once and writes the file again on the next save. Changes that arrive during Play are held and applied to the edit trees when Play stops; the Output says so once per file.

## Properties

The Properties panel shows the class of the selected instance and its properties, grouped by category. Each change is one undo step.

Some properties only appear while a switch on the same instance is on. For example, SoundService's `Occlusion*` tuning properties show only while `SoundOcclusion` is checked.

| Type | Editor |
| --- | --- |
| Boolean | Checkbox |
| Number | Drag value |
| String | Text field |
| Color3 | Colour picker |
| Vector3, Vector2, UDim, UDim2, Rect | One field per component |
| Enum | Drop-down |
| Instance reference | Press the button, then click an instance in the Explorer or the viewport. **×** sets it to nil. |
| Asset | Press the field, then click a file in the Assets panel. Only matching file types can be clicked. **×** clears it. |
| ColorSequence | Gradient preview and a list of keypoints, each with a time and a colour |
| NumberSequence | A list of keypoints, each with a time (T), value (V) and envelope (E) |

Press Esc to cancel an instance or asset pick.

In the sequence editors, the first and last keypoints stay at time 0 and 1. **+ Keypoint** adds one in the widest gap, up to 20. **×** removes one, as long as two remain.

### Attributes

The **Attributes** section lists the instance's attributes with an editor for each value. **×** removes one. To add one, type a name (letters, digits and `_`), pick a type (Boolean, Number, String, Vector3, Color3 or CFrame) and press **+ Add**. Scripts use `SetAttribute` and `GetAttribute`. See [Instances](api/instance.md#baseinstance).

## Assets panel

| Section | Contents |
| --- | --- |
| Scenes | Every scene. The start scene has a star. Double-click to open. Right-click for **Open** and **Set as Start Scene**. **+ New Scene** creates one. |
| Assets | The `assets/` folder. |
| Scripts | The `scripts/` folder. |
| Extension Assets | Each extension's `assets/` folder as `extensions/<crate>/...`, read-only. Shown when an extension has one; see [extension assets](extensions.md#assets). |
| Extensions | The `extensions/` folder and **+ New Extension**. |

Double-clicking a file in Assets does this:

| File | Action |
| --- | --- |
| `.shad` | Opens the [shader graph editor](#shader-editors). |
| `.shadsg` | Opens the [sound graph editor](#sound-graph-editor). |
| `.shadanim` | Opens the [animation editor](#animation-editor). |
| `.fbx` | Inserts the file as a Model of MeshParts in front of the camera. See [FBX models](models.md#inserting-a-model-in-studio). |
| Anything else | Opens it in your system's default program. |

The right-click menu on a file has **Open** (or **Edit Graph**, **Edit Animation**), **Show in Folder** and **Delete**. Shader graphs also have **Open as Text**. FBX files have **Insert LoadModel** and an **Insert Part** submenu that inserts a single mesh. Right-click the Assets header or a folder for **New Shader Graph**, **New Code Shader**, **New Medium Shader**, **New Post Shader**, **New Sound Graph** and **New Terrain Graph**, plus:

- **New Text File** and **New JSON File** create `NewFile.txt` or `NewData.json` (with `{}`) and open it in your system's default program.
- **Import Files…** copies any files you pick into that folder: JSON, text, CSV, or your own formats. A file whose name is taken gets ` (2)`, ` (3)`, ... added.

Scripts read these files with [AssetService:ReadAsync](api/services/AssetService.md#readasync), and they are packed into compiled builds like every other file in `assets/`.

**Delete** moves the file or folder to `.shade/trash/assets/<timestamp>/` after you confirm.

The refresh button at the top of the panel rescans the project. Studio also rescans every 2 seconds.

While a property is waiting for an asset pick, the panel shows a hint and only files of the right type can be clicked.

## Output and the command bar

The Output panel shows messages from scripts, Studio and the compiler.

- Each line shows its time, where it came from and the script line that wrote it. The sources are **Studio**, **Client**, **Server**, **Command** (the command bar), **Worker** (SubscribeAsync workers), **Compile** and **Plugin** *name*.
- Tick **Info**, **Warnings** and **Errors** to filter by level. The counters show how many warnings and errors there are. Click a source name in the header to hide or show its lines. **Search** keeps only lines that contain the text.
- Click a script location (`Workspace.Door:12`) to open that script. By default the file opens in the system's default app. To jump to the line, set **Options > Open scripts with** to an editor command, for example `code --goto {file}:{line}`. `{file}` and `{line}` are replaced; without `{file}` the path is added at the end.
- Printed tables can be expanded. Click the arrow next to `{...}` to open a table, and again on any sub-table.
- Identical lines in a row are grouped into one line with a count (`x5`).
- Right-click a line to copy it, copy everything shown, or open its script.
- **Clear** empties the log.

**Options** in the header holds these settings, which Studio remembers:

| Option | Default | Effect |
| --- | --- | --- |
| Show timestamps | On | The time of each line. |
| Show where output came from | On | The Studio, Client or Server column. |
| Show script locations | On | The clickable script line. |
| Group repeated messages | On | Shows identical lines in a row once, with a count. |
| Clear when Play starts | On | Empties the Output each time Play starts. |
| Log every save | On | Writes a line, with how long the save took, each time the project is saved. |
| Open scripts with | Empty | The editor command for script locations. |

The command bar at the bottom runs Luau.

- Enter runs. Shift+Enter adds a new line. Up and Down recall earlier commands (up to 100) when the text is one line.
- The target selector picks where the code runs.

| Mode | Targets |
| --- | --- |
| Editing | **Scene** (the open scene), **Shared** (the Shared tree), **Server** (the Server tree), **Custom** (the Custom tree, shown when the project has `service custom` services; `game:GetService("Players")` reaches them) |
| Playing | **Client** (the running client), **Server** (the local play server) |

While editing, each tree has its own Luau runtime, stepped every frame, so `task.wait` and signals keep working. Studio compares the tree before and after the command and records all changes as one undo step. Destroyed instances cannot be restored by undo; set `Parent` to nil instead if you want to undo a removal.

```lua
for _, part in workspace:GetDescendants() do
	if part:IsA("BasePart") then
		part.Anchored = true
	end
end
```

## Collision groups

**Modelling > Collision Groups** opens the window. If the scene has no PhysicsService yet, press **Create PhysicsService**.

- Type a name and press **+ Add Group**. Names use letters, digits, spaces, `-` and `_`. There can be up to 32 groups. `Default` always exists.
- Edit a group's name field to rename it. Parts in that group are moved to the new name.
- **Assign** puts the selected parts in a group. **Select** selects every part in it.
- **×** deletes a group. Its parts go back to `Default`.
- The grid below sets which pairs of groups collide. Unticked pairs pass through each other.

Each change is one undo step. See [World](api/world.md).

## Animation editor

**Modelling > Animate** opens the animation editor for the selected Model. A rig is a Model with an anchored PrimaryPart and Bones. Select it and press **Use Selected Rig**.

| Control | What it does |
| --- | --- |
| Name | The animation's name. |
| New | Starts a new 2 second animation. |
| Open… | Lists the `.shadanim` files in `assets/`. |
| Save | Writes `assets/animations/<Name>.shadanim`. |
| Play / Pause | Plays the animation on the rig (Space). |
| Go to start | Moves the playhead to 0. |
| Length | Length in seconds, from 0.1 to 600. |
| Looped | Whether it loops. |
| Priority | Idle, Movement, Action, Action2, Action3 or Action4. |
| Add Key | Records the selected Bone's pose at the playhead. |
| Key All | Records every Bone's pose at the playhead. |
| Add Event | Adds a named event at the playhead. |
| Delete | Deletes the selected key or event (also Delete or Backspace). |
| Curves | Switches between the timeline and the curve view. |

The timeline snaps to 30 frames per second. While the editor is open, the Move and Rotate tools pose the selected Bone instead of moving its offset, and the change is keyed at the playhead. The inspector on the right edits the selected key's easing, direction and overshoot, or the selected event's name and variables. Undo and redo include animation changes. The editor closes when you press Play. See [Animation](api/animation.md).

## Graph editors

The shader, sound and [terrain](terrain-graphs.md) graph editors share the same canvas.

- Drag empty canvas (any mouse button) or scroll to pan. Ctrl + mouse wheel (or pinch) zooms. Double-click empty canvas to fit every node in view. Text is drawn at the current zoom, so it stays sharp when you zoom in.
- Shift-click a node to add it to the selection and Shift-drag to box-select. Ctrl-click a node to drop it from the selection and Ctrl-click empty canvas to clear it. Dragging a selected node moves the whole selection.
- Moving nodes or comments marks the graph unsaved (`*` in the title) without recompiling it.

### Comment boxes

A comment box is a coloured frame with a title that groups nodes. It is drawn behind the nodes and wires.

- To add one, press **C** over the canvas, click **Comment** at the top of the right-click palette, or right-click a node and pick **Add Comment**. If nodes are selected, the comment wraps them. Otherwise it appears at the pointer (or where you right-clicked). Type its title straight away and press Enter.
- Drag the title bar to move the comment together with every node whose centre is inside it, and any smaller comment inside it. Esc cancels the drag.
- Drag an edge or corner to resize it.
- Double-click the title to rename the comment. Right-click the title bar to change the title or colour (8 presets or a custom colour) or to **Delete Comment**. Del or Backspace deletes the selected comment. Deleting a comment keeps its nodes.
- Comments are saved in the graph file as an optional `comments` list (`id`, `title`, `color`, `position`, `size`). Files without comments are saved exactly as before. Comments never change the compiled shader, sound or terrain.

## Shader editors

**New Shader Graph** (right-click the Assets header or a folder) creates `NewShader.shad` in `assets/shaders/`, or in the folder you right-clicked, and opens it in the shader graph editor. See [Graph editors](#graph-editors) for navigation and comment boxes, [Shaders: first steps](shader-basics.md) for a walkthrough and [Shader graph nodes](shader-nodes.md) for every node.

- Right-click the canvas to add a node. Type to search and press Enter.
- Drag from a pin into empty space to add a node that is already wired to it.
- Inputs marked **auto** use the part's or Material's own value. Click one to set a constant. **×** goes back to auto.
- A Parameter node has a name and a default, which is used until a script calls `SetParameter`.
- Right-click a node to duplicate or delete it.
- The header shows whether the graph compiles.
- **Save** writes the file. Parts that use it update right away.

Custom nodes are `.shadnode` files in `assets/shaders/nodes/`.

**New Code Shader** creates `NewShader.shadcode` in the same places and opens it in your system's default program. A code shader is WGSL with a `surface` function:

```wgsl
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let pulse = 0.5 + 0.5 * sin(input.time * 2.0);
    let pattern = shade_fbm(input.uv * 6.0 + vec2<f32>(input.time * 0.1, 0.0), 4);
    out.color = mix(input.color, vec3<f32>(0.2, 0.6, 1.0), pattern);
    out.emissive = vec3<f32>(0.1, 0.3, 0.8) * pattern * pulse;
    return out;
}
```

**New Medium Shader** creates `NewMedium.shadcode` with a `medium` function for an [EffectMedium](api/world.md#effectmedium).

**New Post Shader** creates `NewPostShader.shadcode` with a `post` function for a [ShaderEffect](api/classes/ShaderEffect.md) (see [Post shaders](shaders.md#post-shaders)).

Material, Shadable, EffectMedium, ShaderEffect and PostProcessing use a shader through their `Shader` property. See [Shaders](shaders.md), [Lighting](api/lighting.md) and [World](api/world.md).

A Texture node has **Name** and **Default** fields. A named Texture node is an image parameter: the Properties panel lists it and scripts set it with `SetTexture`. The default image is optional; without one the node samples white and its **HasImage** output is 0 (see [Image parameters](shaders.md#image-parameters)). A Parameter node has a **Type** field that sets the editor the Properties panel uses.

When the selected instance has a shader, the Properties panel shows a **Shader Parameters** section with its parameters and image slots, including slots with no default image. See [Shaders](shaders.md#editing-in-studio).

## Sound graph editor

**New Sound Graph** creates `NewSound.shadsg` in `assets/sounds/`, or in the folder you right-clicked, and opens it. See [Graph editors](#graph-editors) for navigation and comment boxes.

- Right-click the canvas to add nodes, or drag a wire into empty space. Right-click a node to duplicate or delete it.
- The side panel shows a scope of the preview output, a value for each Parameter node that the preview uses (the reset button next to it restores the default), the names of the graph's StreamInput nodes (live audio that extensions such as voice chat feed in; silent in the preview), and a log of the events that Event and Marker nodes fire during a preview.
- Every output takes one wire. Use a Splitter node to send a signal to several places and a Join node to layer streams.
- A constant 1 on a trigger input fires once when the sound starts.
- **Preview** plays the graph through your speakers, without the game's effects. **Stop** stops it. The slider sets the preview volume.
- **Save** writes the file. WiredSounds that are playing pick up the change.

See [Sound](api/sound.md).

## Settings

**Home > Settings** or **File > Settings…** opens the Settings window.

| Tab | Contents |
| --- | --- |
| Studio | The engine source folder used to compile games (empty means the source this Studio was built from), **Check for updates on startup** (see [Updates](#updates)), **Reload extensions when their source changes** (off by default; see [Reloading extensions](extensions.md#reloading-extensions-in-studio)), the package index, Reset panel layout. |
| Appearance | Theme, colours, interface scale and fonts. See [Appearance](#appearance). |
| Project | Project name, game name (used for the executable), author, version, icon, **Splash screen** (the "Made with Shade" splash in compiled games, see [Splash screen](building.md#splash-screen)), the start scene and the scene list. **Apply** saves them to `project.shade`. |
| Compile | Platforms, optimized release build, also build the server, ship the environment key with the server, output folder, game and server build methods, and the [encryption key](building.md#encryption-key) for the game data (masked, saved only in `.shade/pack-key.txt`). **Apply** or **Apply and Compile**. |
| Environment | Environment values. Names are listed with hidden values and a scope picker (Client, Server or Both). Add a value with a name, value and scope, then **Set**. |
| Plugins | The plugins folder, **Open folder**, **Reload plugins**, the loaded plugins and any load errors. |

Studio keeps its own settings (recent projects, panel layout, interface scale, theme, colours, fonts, engine source and window state) in:

| System | File |
| --- | --- |
| Windows | `%APPDATA%\ShadeStudio\settings.json` |
| Linux | `$XDG_CONFIG_HOME/shade-studio/settings.json`, or `~/.config/shade-studio/settings.json` |

Changes are saved about a second after you make them.

### Appearance

Changes apply as you make them.

- **Theme**: Dark (the default), Light, Midnight, High contrast or Custom. Custom starts from the theme you were using and lets you pick the background, text fields, text, weak text, accent (selection), links, warnings, errors, and buttons with their hover colour. **Start from** copies a built-in theme into the custom colours. The Output, Compile window and Packages window take their warning, error and success colours from the theme too.
- **Interface scale** zooms the whole interface (0.75 to 2).
- **Interface font** and **Code font**: Default, the bundled Noto Sans, any font installed on your system (the list is searchable; the code font list shows monospaced fonts unless you tick **Show proportional fonts**), or a `.ttf`/`.otf` file chosen with **File…**. The code font is used by the Output, the command bar and other code text. **Size** scales the font's text from 75% to 150%. Characters a font doesn't have fall back to Studio's built-in fonts, and if a font can't be loaded Studio uses the default and says why in the Output. **Refresh** in the font list finds fonts installed while Studio runs.
- **Reset colours** goes back to the Dark theme; **Reset fonts** goes back to the default fonts at 100%.

## Updates

A Studio installed with the [installer or the install scripts](getting-started.md#install) can update itself. Nothing is downloaded or changed until you choose **Update**.

1. On startup, and every four hours while it runs, Studio asks GitHub for the latest release in the background. The answer is cached in `update-check.json` next to the settings file, so startup asks GitHub at most every 12 hours. Without a network nothing is shown. Turn the check off with **Settings > Studio > Check for updates on startup**. **Help > Check for Updates…** always checks right away.
2. When a newer release exists, a notice in the bottom-right corner says **Shade 0.2.1 is available** with:
   - **Update**: download and install it.
   - **Not now**: hide the notice until Studio restarts. A **Shade 0.2.1 available** button stays at the right end of the menu bar.
   - **Skip this version**: never mention this version again. A manual check still shows it.
   - **Release notes**: opens the Updates window with the notes and a link to GitHub.
3. **Update** downloads the archive for your system, checks it against the release's `SHA256SUMS`, unpacks it into `.staging` inside the install folder and fetches the engine source at the new tag. You can keep working. Then it swaps the new programs into `bin/` and switches `source/` to the new tag. If any step fails, the previous files are put back and the notice shows the error.
4. The notice then asks **Shade 0.2.1 is installed. Restart to load it?**
   - **Restart now** closes Studio the normal way (it asks to save unsaved changes) and reopens the new version with the same project.
   - **Later** keeps working with the running version. A **Restart to update** button stays in the menu bar, and the next launch loads the new version.

On Linux the new files are renamed over the old ones, which is safe while Studio runs. Windows can't replace a running program, so the running `.exe` files are moved into `.trash` in the install folder first and deleted the next time Studio starts.

When [shade-sar](getting-started.md#shade-sar) is installed next to Studio, **Update** updates it too, from the same release and with the same checks. A release without a shade-sar download keeps the installed one, and the notice says so. The Updates window (**Help > Check for Updates…**) has a **shade-sar** line with the installed version and an **Install** or **Remove** button. **Install** fetches the shade-sar of the release Studio came from.

A Studio built from source (`cargo run`, `target/`), one unpacked by hand, or one whose folder is read-only shows **Updates are managed by your build** instead of **Update**: update those with git or the installer.

## Window state and F11

Studio remembers the window size, position, and whether it was maximized or fullscreen. F11 toggles borderless fullscreen. Runs with `--screenshot` do not change the saved window state.

On Linux, Studio installs `~/.local/share/applications/shade-studio.desktop` and a 256 px icon under `~/.local/share/icons/hicolor/` (or the same paths under `$XDG_DATA_HOME`). Wayland ignores window icons and matches the app id `shade-studio`, so this is how the icon appears.

## Play mode

Press **Play** or F5.

- Studio saves FileStorage models, then copies the scene, the Shared tree and the client's Custom services into a play game, and the Server tree, the Shared tree and the server's Custom services into the server game.
- A local server starts on `127.0.0.1` with a free port. It runs ServerScriptService. The status line shows its address.
- The client connects to it and runs GameScriptService.
- The Explorer shows the running client game and the running server tree. Changes there are live but not saved, and they are not undoable.
- Click the viewport to give the game keyboard and mouse input. Esc gives it back.
- The animation editor closes and Compile is disabled.
- Changes to the open project files made by other programs are queued and applied when Play stops (see [Editing project files outside Studio](#editing-project-files-outside-studio)).

Press **Stop**, F5 or Shift+F5 to end the session. Play also stops when a client or server script calls `RunService:Shutdown()`. Studio waits up to 3 seconds for scripts to close.

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| Ctrl+S | Save |
| Ctrl+Z | Undo |
| Ctrl+Y or Ctrl+Shift+Z | Redo |
| F5 | Play, or stop while playing |
| Shift+F5 | Stop |
| Del | Delete the selection |
| Ctrl+D | Duplicate the selection |
| F2 | Rename |
| Ctrl+1 to Ctrl+4 | Select, Move, Scale, Rotate tool |
| Ctrl+L | Toggle World and Local space |
| F11 | Toggle fullscreen |
| Esc | Cancel a pick, or release game input |
| Space | Play or pause in the animation editor |
| C | Add a comment box in a graph editor (with the pointer over the canvas) |
| Del or Backspace | Delete the selected comment box in a graph editor |

Except for Ctrl+S and F11, shortcuts are ignored while you type in a text field.
