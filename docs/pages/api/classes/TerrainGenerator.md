# TerrainGenerator

Generates voxel terrain from a terrain graph (a `.shadterrain` asset made in Studio's node editor). See the [Terrain graphs](../../terrain-graphs.md) guide for the editor and every node.

- **Inherits:** [BaseInstance](BaseInstance.md) › **TerrainGenerator**
- **Creatable:** `Instance.new("TerrainGenerator")`. Studio's Insert menu lists it under Voxels.

Put it in Workspace (or under VoxelService). It writes into the game's VoxelService field, the same field `VoxelService:Draw` uses, so meshing, water, foam, grass, collision, raycasts and `VoxelService:GetWaterLevel` work on generated terrain. The code-driven API (`NewChunk`, `NewGraph`, `Draw`, `VoxelGraph`, modifiers) is unchanged and can be mixed with it.

While `Enabled`, it generates by itself: in Studio's edit mode as a live preview (changes regenerate after a short pause) and in Play and published games when the scene starts. Generation runs on worker threads, nearest blocks first, and never blocks the frame. The terrain is not saved with the scene; it is rebuilt from the graph.

The graph is evaluated in the generator's space: its `CFrame` position is the origin and only its yaw (turn around Y) is used. Each generator owns the blocks it writes; regenerating replaces them, `Clear` removes them, and deleting the generator removes them too. Overlapping generators overwrite each other block by block.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on TerrainGenerator too. They are listed on those pages and not repeated here.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Graph | [AssetRef](../datatypes.md#assetref)`?` (TerrainGraph) | `nil` | The `.shadterrain` asset to evaluate. In Studio, press the field and click a terrain graph in the Assets panel. From Luau, assign `AssetService:GetAsset("terrain/Hills.shadterrain")`. |
| Seed | `number` | `1` | Changes every noise node in the graph. The same seed always gives the same terrain. |
| Enabled | `boolean` | `true` | When on, the generator keeps its terrain up to date by itself. When off, it only generates when a script calls `GenerateAsync` or `GenerateRegionAsync`; the terrain it already made stays. |
| Mode | `Enum.TerrainMode` | `Enum.TerrainMode.Region` | `Region` generates the box given by `CFrame` and `Size` (the terrain is clipped to it). `Streaming` generates columns within `StreamingRadius` of the `FocusPart` (or the camera) between the box's bottom and top, and removes blocks farther than `UnloadRadius`. |
| CFrame | [CFrame](../datatypes.md#cframe) | `CFrame.identity` | Origin of the graph's space and center of the region. Only the position and the yaw are used. |
| Size | [Vector3](../datatypes.md#vector3) | `Vector3.new(256, 128, 256)` | The region's size in studs. In `Streaming` mode only `Size.Y` is used (the height band). |
| StreamingRadius | `number` | `256` | How far around the focus `Streaming` mode generates, in studs. |
| UnloadRadius | `number` | `384` | `Streaming` mode removes generated blocks farther than this from the focus. |
| FocusPart | [BasePart](BasePart.md)`?` | `nil` | The part streaming follows. Empty means the camera. |

## Methods

| Method | Description |
| --- | --- |
| [GenerateAsync](#generateasync)`(): number` | *Yields.* Generates the whole region (or, in `Streaming` mode, everything within `StreamingRadius` of the focus) now and returns the number of blocks written. |
| [GenerateRegionAsync](#generateregionasync)`(cframe: CFrame, size: Vector3): number` | *Yields.* Generates the box given by `cframe` and `size` (world space), clipped to that box, and returns the number of blocks written. |
| [Clear](#clear)`(): number` | *Yields.* Removes every block this generator wrote and returns how many. |
| [SetParameter](#setparameter)`(name: string, value: number \| boolean \| Vector3 \| Vector2 \| Color3 \| Material \| string \| nil): ()` | Overrides a Parameter node of the graph: a number, boolean, Vector3, Color3, or a Material (instance or name) for Material Parameter nodes. |
| [GetParameter](#getparameter)`(name: string): any` | The override set with `SetParameter`, or `nil`. |
| [ClearParameter](#clearparameter)`(name: string): ()` | Removes an override. |
| [GetGeneratedBlockCount](#getgeneratedblockcount)`(): number` | How many blocks this generator currently owns in the field. |

### GenerateAsync

```lua
TerrainGenerator:GenerateAsync(): number
```

*Yields.*

Generates the whole region (or, in `Streaming` mode, everything within `StreamingRadius` of the focus) now and returns the number of blocks written. Errors if the graph has errors.

### GenerateRegionAsync

```lua
TerrainGenerator:GenerateRegionAsync(cframe: CFrame, size: Vector3): number
```

*Yields.*

Generates the box given by `cframe` and `size` (world space), clipped to that box, and returns the number of blocks written. Use it to build terrain in pieces.

### Clear

```lua
TerrainGenerator:Clear(): number
```

*Yields.*

Removes every block this generator wrote and returns how many. Auto-generation stays off until a property changes or `GenerateAsync` runs.

### SetParameter

```lua
TerrainGenerator:SetParameter(name: string, value: number | boolean | Vector3 | Vector2 | Color3 | Material | string | nil): ()
```

Overrides a Parameter node of the graph: a number, boolean, Vector3, Color3, or a Material (instance or name) for Material Parameter nodes. `nil` goes back to the default. The terrain regenerates.

### GetParameter

```lua
TerrainGenerator:GetParameter(name: string): any
```

The override set with `SetParameter`, or `nil`.

### ClearParameter

```lua
TerrainGenerator:ClearParameter(name: string): ()
```

Removes an override.

### GetGeneratedBlockCount

```lua
TerrainGenerator:GetGeneratedBlockCount(): number
```

How many blocks this generator currently owns in the field.

## Events

| Event | Handler receives | Description |
| --- | --- | --- |
| [Progress](#progress) | `number, number` | Fires `(done, total)` blocks while a generation runs. |
| [Generated](#generated) | `number, number` | Fires `(blocks, seconds)` when a generation finishes. |

### Progress

```lua
TerrainGenerator.Progress: GameBindableInput<number, number>
```

The handler receives `number, number`.

Fires `(done, total)` blocks while a generation runs.

### Generated

```lua
TerrainGenerator.Generated: GameBindableInput<number, number>
```

The handler receives `number, number`.

Fires `(blocks, seconds)` when a generation finishes.

## Example

```lua
local terrainGenerator = Instance.new("TerrainGenerator")
```

## See also

- [Terrain graphs › TerrainGenerator](../../terrain-graphs.md#terraingenerator)
