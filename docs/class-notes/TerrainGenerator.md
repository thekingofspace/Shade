Generates voxel terrain from a terrain graph (a `.shadterrain` asset made in Studio's node editor). See the [Terrain graphs](../../terrain-graphs.md) guide for the editor and every node.

Put it in Workspace (or under VoxelService). It writes into the game's VoxelService field, the same field `VoxelService:Draw` uses, so meshing, water, foam, grass, collision, raycasts and `VoxelService:GetWaterLevel` work on generated terrain. The code-driven API (`NewChunk`, `NewGraph`, `Draw`, `VoxelGraph`, modifiers) is unchanged and can be mixed with it.

While `Enabled`, it generates by itself: in Studio's edit mode as a live preview (changes regenerate after a short pause) and in Play and published games when the scene starts. Generation runs on worker threads, nearest blocks first, and never blocks the frame. The terrain is not saved with the scene; it is rebuilt from the graph.

The graph is evaluated in the generator's space: its `CFrame` position is the origin and only its yaw (turn around Y) is used. Each generator owns the blocks it writes; regenerating replaces them, `Clear` removes them, and deleting the generator removes them too. Overlapping generators overwrite each other block by block.

## Properties

### Graph

The `.shadterrain` asset to evaluate. In Studio, press the field and click a terrain graph in the Assets panel. From Luau, assign `AssetService:GetAsset("terrain/Hills.shadterrain")`.

### Seed

Changes every noise node in the graph. The same seed always gives the same terrain.

### Enabled

When on, the generator keeps its terrain up to date by itself. When off, it only generates when a script calls `GenerateAsync` or `GenerateRegionAsync`; the terrain it already made stays.

### Mode

`Region` generates the box given by `CFrame` and `Size` (the terrain is clipped to it). `Streaming` generates columns within `StreamingRadius` of the `FocusPart` (or the camera) between the box's bottom and top, and removes blocks farther than `UnloadRadius`.

### CFrame

Origin of the graph's space and center of the region. Only the position and the yaw are used.

### Size

The region's size in studs. In `Streaming` mode only `Size.Y` is used (the height band).

### StreamingRadius

How far around the focus `Streaming` mode generates, in studs.

### UnloadRadius

`Streaming` mode removes generated blocks farther than this from the focus.

### FocusPart

The part streaming follows. Empty means the camera.

## Methods

### GenerateAsync [yields]

Generates the whole region (or, in `Streaming` mode, everything within `StreamingRadius` of the focus) now and returns the number of blocks written. Errors if the graph has errors.

### GenerateRegionAsync [yields]

Generates the box given by `cframe` and `size` (world space), clipped to that box, and returns the number of blocks written. Use it to build terrain in pieces.

### Clear [yields]

Removes every block this generator wrote and returns how many. Auto-generation stays off until a property changes or `GenerateAsync` runs.

### SetParameter

Overrides a Parameter node of the graph: a number, boolean, Vector3, Color3, or a Material (instance or name) for Material Parameter nodes. `nil` goes back to the default. The terrain regenerates.

### GetParameter

The override set with `SetParameter`, or `nil`.

### ClearParameter

Removes an override.

### GetGeneratedBlockCount

How many blocks this generator currently owns in the field.

## Events

### Progress

Fires `(done, total)` blocks while a generation runs.

### Generated

Fires `(blocks, seconds)` when a generation finishes.
