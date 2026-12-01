# VoxelGraph

Describes how chunks connect and which materials go where.

- **Inherits:** [BaseInstance](BaseInstance.md) › **VoxelGraph**
- **Creatable:** `Instance.new("VoxelGraph")`. Studio's Insert menu lists it under Voxels.

Make one with `VoxelService:NewGraph()`.

Drawing a graph draws all its chunks at once. Linked chunks melt into each other over the blend distance, and their materials mix with a natural, noisy edge.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on VoxelGraph too. They are listed on those pages and not repeated here. VoxelGraph adds no properties or events of its own.

## Methods

| Method | Description |
| --- | --- |
| [Add](#add)`(chunk: VoxelChunk): ()` | Adds a chunk to the graph without linking it. |
| [Link](#link)`(a: VoxelChunk, b: VoxelChunk, blend: number?): ()` | Smoothly joins two chunks. |
| [Unlink](#unlink)`(a: VoxelChunk, b: VoxelChunk): ()` | Removes a link. |
| [Layer](#layer)`(chunk: VoxelChunk, material: Material, rules: { MinHeight: number?, MaxHeight: number?, MinSlope: number?, MaxSlope: number?, Depth: number?, Blend: number? }?): ()` | Gives part of a chunk another material. |
| [ClearLayers](#clearlayers)`(chunk: VoxelChunk?): ()` | Removes the layers of one chunk, or all layers when `chunk` is `nil`. |
| [Blades](#blades)`(chunk: VoxelChunk, blades: BladeModifier, rules: { Material: Material? }?): ()` | Grows `blades` on `chunk`. |
| [Waves](#waves)`(chunk: VoxelChunk, waves: { WaveModifier \| { Amplitude: number?, Wavelength: number?, Speed: number?, Direction: Vector3?, Choppiness: number?, Detail: number?, Phase: number? } }): ()` | Sets the waves of `chunk` in this graph and makes it water. |
| [ClearWaves](#clearwaves)`(chunk: VoxelChunk?): ()` | Removes the graph waves of one chunk, or of every chunk when `chunk` is `nil`. |
| [GetChunks](#getchunks)`(): { VoxelChunk }` | Returns the chunks in the graph. |
| [Draw](#draw)`(): ()` | Draws the graph. |

### Add

```lua
VoxelGraph:Add(chunk: VoxelChunk): ()
```

Adds a chunk to the graph without linking it.

### Link

```lua
VoxelGraph:Link(a: VoxelChunk, b: VoxelChunk, blend: number?): ()
```

Smoothly joins two chunks. `blend` is the size of the join in studs (default 2). Linking adds both chunks to the graph.

### Unlink

```lua
VoxelGraph:Unlink(a: VoxelChunk, b: VoxelChunk): ()
```

Removes a link.

### Layer

```lua
VoxelGraph:Layer(chunk: VoxelChunk, material: Material, rules: { MinHeight: number?, MaxHeight: number?, MinSlope: number?, MaxSlope: number?, Depth: number?, Blend: number? }?): ()
```

Gives part of a chunk another material. Layers are checked in the order you add them, and the first one that matches wins. Voxels that match no layer use the chunk's own `Material`.

| Rule | Meaning |
| --- | --- |
| MinHeight, MaxHeight | World height range in studs. |
| MinSlope, MaxSlope | Surface angle in degrees. 0 is flat ground, 90 is a wall. |
| Depth | Only the top `Depth` studs below the surface. Dig deeper and the next layer shows. |
| Blend | Adds noise to the edges in studs, so layers don't meet in straight lines. |

```lua
graph:Layer(hill, grass, { MaxSlope = 35, Depth = 1.5, Blend = 2 })
graph:Layer(hill, dirt, { MaxSlope = 55, Depth = 4, Blend = 2 })
```

### ClearLayers

```lua
VoxelGraph:ClearLayers(chunk: VoxelChunk?): ()
```

Removes the layers of one chunk, or all layers when `chunk` is `nil`.

### Blades

```lua
VoxelGraph:Blades(chunk: VoxelChunk, blades: BladeModifier, rules: { Material: Material? }?): ()
```

Grows `blades` on `chunk`. With `Material`, only voxels of that layer get blades, for example only the grass layer of a hill. A chunk with graph blade rules ignores BladeModifiers inside it.

### Waves

```lua
VoxelGraph:Waves(chunk: VoxelChunk, waves: { WaveModifier | { Amplitude: number?, Wavelength: number?, Speed: number?, Direction: Vector3?, Choppiness: number?, Detail: number?, Phase: number? } }): ()
```

Sets the waves of `chunk` in this graph and makes it water. Each entry is a layer: a [WaveModifier](WaveModifier.md) (it can live anywhere, and changes to it show up right away) or a table with the same fields. Tables are fixed when you call `Waves`. Calling it again for the same chunk replaces its list. A chunk with graph waves ignores the WaveModifiers inside it.

| Field | Default | Description |
| --- | --- | --- |
| Amplitude | `0.5` | Height in studs. |
| Wavelength | `12` | Distance between crests in studs. |
| Speed | `4` | Studs per second. |
| Direction | `Vector3.new(1, 0, 0)` | Direction of travel. Only X and Z are used. |
| Choppiness | `0.6` | 0 (round) to 1 (sharp crests). |
| Detail | `1` | 1 to 8 waves mixed, like WaveModifier's `Detail`. A table is one wave unless you raise it. |
| Phase | `0` | Shifts the wave along its direction, in radians. Use it to offset two otherwise equal layers. |

```lua
local swell = Instance.new("WaveModifier")
swell.Amplitude = 2
swell.Wavelength = 64
swell.Speed = 15
swell.Choppiness = 0.85

local graph = VoxelService:NewGraph()
graph:Add(ocean)
graph:Waves(ocean, {
	swell,
	{ Amplitude = 0.25, Wavelength = 9, Speed = 5, Direction = Vector3.new(0.3, 0, 1), Detail = 3 },
})
VoxelService:Draw(graph)
```

A pond with one gentle wave:

```lua
graph:Waves(pond, { { Amplitude = 0.2, Wavelength = 10, Speed = 2, Choppiness = 0 } })
```

### ClearWaves

```lua
VoxelGraph:ClearWaves(chunk: VoxelChunk?): ()
```

Removes the graph waves of one chunk, or of every chunk when `chunk` is `nil`. Those chunks use their own WaveModifiers again on the next draw.

### GetChunks

```lua
VoxelGraph:GetChunks(): { VoxelChunk }
```

Returns the chunks in the graph.

### Draw

```lua
VoxelGraph:Draw(): ()
```

Draws the graph. Same as `VoxelService:Draw(graph)`.

## Example

```lua
local voxelGraph = Instance.new("VoxelGraph")
```

## See also

- [Voxels › VoxelGraph](../voxels.md#voxelgraph)
