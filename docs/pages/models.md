# Importing and exporting models

Studio's **Home** tab has **Import** and **Export** buttons. They move instances in and out of a project as files:

| Format | Extension | Import | Export | What it carries |
| --- | --- | --- | --- | --- |
| Shade model | `.ssmf` | yes | yes | The instances, their scripts and every asset they use |
| Roblox model | `.rbxm`, `.rbxmx` | yes | yes | Instances and properties; scripts as source |
| Roblox place | `.rbxl`, `.rbxlx` | yes | no | The place's Workspace, StarterGui, scripts and storage |

Both steps run in the background, then the result lands in the scene as one undo step and is selected. A report window lists anything that changed on the way.

To package a folder as a mod that games load while they run, export it as a SAR instead: see [Mods (SAR files)](mods.md).

3D models from Blender and other modeling tools come in as FBX files. You don't import those with these buttons: you put them in `assets/` and use them from there. See [FBX models](#fbx-models).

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

From Roblox places: Workspace contents go to Workspace, StarterGui to GameUI, ServerScriptService to ServerScriptService, SoundService to SoundService, ReplicatedStorage, ReplicatedFirst, StarterPack and StarterPlayer and ServerStorage each become a Folder in the scene's GameStorage (Shade servers hold no instances, so ServerStorage's contents end up on the client; the import report says so). Lighting and other services are not imported.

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

## FBX models

Shade loads 3D models from FBX files, binary or ASCII. FBX is the only 3D model format the engine reads. Other model files, such as glTF (`.glb`, `.gltf`) and OBJ, can't be used by a MeshPart, and double-clicking one in Studio opens it in your system's default program. Export your models as FBX.

An FBX file is not converted or copied into the scene. It stays in `assets/`, and MeshParts and Animations point at it by path. The engine loads the file when something first needs it, and every part that uses the file shares that loaded copy.

### Adding an FBX file

1. Copy the `.fbx` file into the project's `assets/` folder, for example `assets/models/Robot.fbx`.
2. Studio finds it within 2 seconds, or at once if you press refresh at the top of the [Assets panel](studio.md#assets-panel).

Compiled games pack the file into the [game data](building.md#game-data) with the other assets.

If the file can't be read, the Assets panel shows the error where the file's meshes would be listed (in its right-click menu, and in the list shown while picking a mesh). Inserting it opens an error window.

### Inserting a model in Studio

| In the Assets panel | Result |
| --- | --- |
| Double-click the file, or right-click it and choose **Open** or **Insert LoadModel** | The whole file as a Model, with its pivot 16 studs in front of the camera |
| Right-click the file, then **Insert Part** and a mesh name | That mesh alone as one MeshPart, centered 16 studs in front of the camera |

An `.fbx` row in the Assets panel also expands to list its meshes (double-click or right-click one to insert just that part) and its animation clips (hover for the AnimationId, right-click to copy it). The file's right-click menu has the same lists under **Insert Part** and **Copy AnimationId**. An insert is one undo step, and the new instance is selected.

The Model is named after the file:

```text
Model "Robot"         PrimaryPart = RootPart
├── RootPart          invisible, anchored, CanCollide off
├── MeshPart "Body"   one per mesh in the file
├── MeshPart "Head"
└── MeshPart "Wheel"
```

- Every MeshPart is anchored and keeps its place relative to the others, as laid out in the file. Its `Color` is the base color of its mesh's first material, or white when the mesh has none.
- `RootPart` is an invisible Part, 0.2 studs thick, as wide and deep as the model's bounding box and centered on the bottom of that box. It doesn't collide or cast a shadow. It is the model's `PrimaryPart`, so the model's pivot is the bottom center of the model.
- To play the file's animation clips, insert an AnimationController into the Model and an Animator into that. See [FBX animations](api/animation.md#fbx-animations).

These are ordinary instances, saved with the scene. Only each MeshPart's `MeshId` refers back to the file.

### MeshId and FBX meshes

A [MeshPart](api/world.md#meshpart)'s `MeshId` is the file's path inside `assets/`, then `#` and the name of one mesh in the file:

| MeshId | Mesh drawn |
| --- | --- |
| `models/Props.fbx#Barrel` | The mesh named `Barrel` |
| `models/Props.fbx` | The first mesh in the file |

In Studio, press the MeshId field in Properties, then click a mesh in the Assets panel. While you pick, each FBX file opens into a list of its meshes, and other files are greyed out. Scripts get the reference from `AssetService:GetAsset`:

```lua
local assets = game:GetService("AssetService")
local barrel = Instance.new("MeshPart")
barrel.MeshId = assets:GetAsset("models/Props.fbx#Barrel")
barrel.Anchored = true
barrel.Position = Vector3.new(0, 5, 0)
barrel.Parent = workspace
```

Mesh names come from the file:

- A mesh is named after the object (node) that holds it, not after the mesh data, with spaces at either end removed.
- An object without a name gives `Mesh`.
- Repeated names are numbered: the second `Wheel` becomes `Wheel2`, the third `Wheel3`.

`GetAsset` checks that the file exists, but not that the mesh does. A MeshPart whose mesh name isn't in the file, or whose file can't be read, is never drawn, and it collides and is hit by raycasts as a plain block of its `Size`. No error is printed. Renaming an object in your modeling tool renames its mesh, so check the names in the Assets panel's mesh list after re-exporting.

### What is imported

| In the FBX file | In Shade |
| --- | --- |
| Meshes | One mesh for each object that has geometry. Polygons are split into triangles. Objects whose geometry has no faces are skipped. |
| Normals | Read from the file, or generated when the file has none. |
| UVs | The first UV set. `TextureId`, and a [Texture](api/world.md#texture) whose `Mapping` is `Mesh`, use it. |
| Materials | Only the base color of each mesh's first material. Studio's insert and FileStorage set it as the MeshPart's `Color`; a MeshPart whose `MeshId` you set yourself keeps its own `Color`. |
| Textures | Not loaded. Put the image in `assets/` and set the MeshPart's `TextureId`, or use a [Material](api/world.md#material) or a [Texture](api/world.md#texture). |
| Vertex colors | Not imported. |
| Animation stacks (takes) | Animation clips. See [FBX animations](api/animation.md#fbx-animations). |
| Empty objects (nulls) and bones | No instances. Their movement still counts in animation clips: animating one moves the meshes under it. Bones don't become [Bone](api/animation.md#bone) instances. |
| Skinning | The bone weights (up to 4 per vertex) and bind poses. A skinned mesh bends with its armature on the GPU while a clip from the same file plays; otherwise it shows its bind pose. See [Skinned meshes](api/animation.md#skinned-meshes). |
| Cameras, lights, blend shapes | Not imported. |

### Units, axes and size

- Shade converts the file to its own axes, Y up, whatever axes it was saved with.
- Lengths are converted from the unit stored in the file to studs, at 1 stud = 0.28 m. A 1 m cube comes in about 3.6 studs wide, and a 1.8 m character about 6.4 studs tall.
- Each object's position, rotation and scale from the file are applied to its mesh's vertices, which are then centered on their bounding box. The MeshPart's `CFrame` is that center, with no rotation, and `MeshSize` is the box's size in studs. The part's pivot is therefore the center of the mesh, not the object's origin in your modeling tool.
- The mesh is stretched to fill `Size`. Inserted MeshParts start with `Size` equal to `MeshSize`. A new MeshPart whose `Size` is still the default `4, 1, 2` takes `MeshSize` when its mesh first loads.
- Changing `MeshId` clears `MeshSize` until the new mesh loads. If `Size` isn't the default, the new mesh is stretched to the current `Size`.

If a model comes in at the wrong size, fix the unit or scale in your exporter, or set the Model's `Scale` (for an animated model, before loading its animations; see [Problems with FBX clips](api/animation.md#problems-with-fbx-clips)).

### Collisions

- An anchored MeshPart collides with the mesh's exact triangles.
- An unanchored MeshPart collides with the mesh's convex hull: a wrap around the outside, with holes and dents filled in. An unanchored cup can't hold anything.
- Colliders are built on a background thread after the mesh loads. Until then the part collides as a block of its `Size`.
- Raycasts hit the mesh's triangles.

Inserted MeshParts are anchored, and the RootPart doesn't collide.

### Loading FBX files from scripts

[FileStorage](api/services/FileStorage.md) turns an `.fbx` file into a Folder named after the file:

```text
Folder "Robot"
├── MeshPart "Body"      one per mesh, at the origin
├── MeshPart "Head"
├── Model "LoadModel"    the whole file, built like Studio's insert
├── Animation "Walk"     one per animation clip, AnimationId set
└── Animation "Idle"
```

The loose MeshParts are anchored and sit at the origin. `LoadModel` has its parts where the file puts them. Each load returns a new copy with no parent. `LoadAsync` reads the file on a background thread and only the calling script waits; indexing (`FileStorage.Robot`) reads it on the spot and holds up the frame.

```lua
local FileStorage = game:GetService("FileStorage")

local imported = FileStorage:LoadAsync("models/Robot.fbx")
local robot = imported:FindFirstChild("LoadModel")
robot.Name = "Robot"
robot:PivotTo(CFrame.new(0, 0, 10))
robot.Parent = workspace
```

### FBX limits

- FBX is the only 3D model format.
- Each mesh gets one color, from its first material. Textures, vertex colors and extra UV sets aren't imported.
- FBX bones don't become Bones. Skinned meshes bend only while a clip from their own file plays, with at most 256 bones per mesh, and collisions and raycasts always use the bind pose. See [Skinned meshes](api/animation.md#skinned-meshes).
- Shade doesn't watch FBX files for changes. Parts keep the copy they loaded, so after re-exporting a file, restart Studio to be sure the new version is used.
- Exporting to Roblox drops the mesh; see [Exporting to Roblox](#exporting-to-roblox).
