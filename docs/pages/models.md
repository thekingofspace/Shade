# Importing and exporting models

Studio's **Home** tab has **Import** and **Export** buttons. They move instances in and out of a project as files:

| Format | Extension | Import | Export | What it carries |
| --- | --- | --- | --- | --- |
| Shade model | `.ssmf` | yes | yes | The instances, their scripts and every asset they use |
| Roblox model | `.rbxm`, `.rbxmx` | yes | yes | Instances and properties; scripts as source |
| Roblox place | `.rbxl`, `.rbxlx` | yes | no | The place's Workspace, StarterGui, scripts and storage |

Both steps run in the background, then the result lands in the scene as one undo step and is selected. A report window lists anything that changed on the way.

## Shade models (.ssmf)

SSMF (Shade Serialized Model Format) is a single file for sharing models between Shade projects. Exporting a selection writes:

- the instances, with all properties, attributes and tags, in Shade's compact binary tree format;
- the source of every Script and ModuleScript in the selection;
- every asset file the instances use: images, meshes, sounds, fonts, animations, shader graphs and shader code, sound graphs, and shader textures.

Assets are followed recursively. If an exported file refers to another file, that file is included too: a shader graph's texture node, a texture named in shader code, a glTF model's buffers and images, an OBJ's material library and its maps, or an asset path written in quotes in an exported script (such as `AssetService:GetAsset("sounds/open.ogg")`). Paths are matched relative to `assets/` and relative to the file that mentions them. Files the model points at that don't exist are listed in the report.

Everything after the header is compressed with LZ4.

When you import an `.ssmf`:

- Asset files are written into `assets/` at their original paths. A file that is already there with the same content is reused.
- If a *different* file already has the same name, the model's copy is saved next to it as `name (imported).ext`, and the imported instances, scripts and text assets that referred to it are pointed at the new name.
- Scripts are recreated as files in the project's script layout for wherever the instances land, without overwriting existing files.
- Instances get new UUIDs, so you can import the same model more than once.

## Where imported instances go

| Instance | Goes to |
| --- | --- |
| ScreenGui | GameUI |
| Script (and Roblox LocalScript) | GameScriptService |
| ModuleScript | GameModuleService (shared tree) |
| Sound | SoundService |
| Everything else | Workspace |

From Roblox places: Workspace contents go to Workspace, StarterGui to GameUI, ServerScriptService to ServerScriptService, SoundService to SoundService, and ReplicatedStorage, ReplicatedFirst, ServerStorage, StarterPack and StarterPlayer each become a Folder in RenderedStorage. Lighting and other services are not imported.

## Roblox conversion

Properties are copied by name when the Shade class has a property of the same name and a compatible type, including enums (matched by item name), attributes, tags and object references (Weld parts, Model.PrimaryPart). Roblox is read and written with the rbx-dom libraries and its reflection database, so exported values use Roblox's exact property types.

### Importing from Roblox

| Roblox | Becomes in Shade |
| --- | --- |
| Script, LocalScript, ModuleScript | Script or ModuleScript with the same source. The report says "*X* was brought over but may not function", because Roblox APIs differ from Shade's. |
| TextButton | TextLabel with a UISink child, so clicks work through UISink events |
| ImageButton | ImageLabel with a UISink |
| TextBox | TextLabel with a focusable UISink; handle typing through the UISink |
| MeshPart, UnionOperation and other solid-modeling parts | A block Part of the same size and color (Roblox meshes and unions can't be downloaded) |
| WedgePart, CornerWedgePart | Part with Shape Wedge |
| TrussPart, SpawnLocation, Seat and similar | Part |
| ImageLabel with an image, Sound with a SoundId | The same class with an empty image or sound (Roblox assets can't be downloaded) |
| WeldConstraint, Motor6D | Weld (WeldConstraint keeps the parts' current offset) |
| ClickDetector | InputSinkDetector |
| StringValue, IntValue, NumberValue, BoolValue and the other value objects | Folder with a `Value` attribute |
| Configuration | Folder |
| Any other class with children | Folder, so the children are kept |
| Any other class without children | Left out |

Terrain and cameras are skipped.

### Exporting to Roblox

| Shade | Becomes in Roblox |
| --- | --- |
| TextLabel or ImageLabel with a UISink child | TextButton or ImageButton (the UISink is dropped) |
| Script | LocalScript, or Script when it is under ServerScriptService |
| ModuleScript | ModuleScript |
| SyncFolder | Folder |
| InputSinkDetector | ClickDetector |
| Union | Model of its parts |
| MeshPart, EditableMesh | MeshPart without a mesh (set MeshId in Roblox) |
| Classes Roblox doesn't have (Shadable, EffectMedium, voxel and sound graph classes, …) | Folder when they have children, otherwise left out |

Scripts are exported with their source. Assets are not: Roblox needs its own asset IDs.

## Automation

The Studio IPC has `import_model { file }` and `export_model { paths, file }` actions that do the same thing without file dialogs. See [Studio IPC](ipc.md).
