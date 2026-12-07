# Voxels

Voxels are smooth, editable terrain built from code. You describe shapes as chunks, connect them with a VoxelGraph, and draw them into [VoxelService](services/VoxelService.md). Drawn voxels are not instances. They live in VoxelService as one shared field, with collision and lighting like parts.

Voxels only exist while the game runs. They are never saved. When the scene switches, all voxels are deleted, so scripts in the new scene build their own.

To design terrain visually instead, build a node graph in Studio and let a [TerrainGenerator](classes/TerrainGenerator.md) evaluate it into the same field: see [Terrain graphs](../terrain-graphs.md). Generated terrain works with everything on this page.

## How it works

1. `VoxelService:NewChunk(position, size)` makes a [VoxelChunk](#voxelchunk): a shape with a material.
2. Put modifiers inside chunks, such as a [WaveModifier](#wavemodifier).
3. Optionally make a [VoxelGraph](#voxelgraph) to blend chunks together and to give one chunk several materials.
4. `VoxelService:Draw(chunkOrGraph)` adds the shapes to the field. After that, changing or destroying the chunk does not change the drawn voxels.
5. Change the field at runtime with `Remove`, `Warp` and `Smooth`.

The field is split into blocks of 16 by 16 by 16 voxels. Only blocks that change are rebuilt, on background threads. Each block becomes one mesh and one static collider. `VoxelService.VoxelSize` sets how many studs one voxel is (default 1).

```lua
local VoxelService = game:GetService("VoxelService")

local rock = Instance.new("Material")
rock.Color = Color3.fromRGB(110, 105, 100)
local grass = Instance.new("Material")
grass.Color = Color3.fromRGB(70, 140, 55)
local sand = Instance.new("Material")
sand.Color = Color3.fromRGB(215, 195, 140)
local water = Instance.new("Material")
water.Color = Color3.fromRGB(40, 110, 170)
water.Roughness = 0.15

local hill = VoxelService:NewChunk(Vector3.new(-160, 13, 0), Vector3.new(80, 26, 70))
hill.Shape = Enum.VoxelShape.Terrain
hill.Material = rock

local beach = VoxelService:NewChunk(Vector3.new(-108, 2.5, 0), Vector3.new(34, 5, 70))
beach.Material = sand
beach.Smoothness = 0.6

local sea = VoxelService:NewChunk(Vector3.new(-70, 1.5, 0), Vector3.new(46, 3, 70))
sea.Material = water
sea.CanCollide = false
Instance.new("WaveModifier", sea)

local graph = VoxelService:NewGraph()
graph:Link(hill, beach, 6)
graph:Link(beach, sea, 2)
graph:Layer(hill, grass, { MaxSlope = 35, Depth = 1.5, Blend = 2 })

VoxelService:Draw(graph)
```

## Materials

Voxels use [Material](world.md#material) instances. `Color`, `Roughness`, `Metalness`, `Emissive`, `EmissiveStrength`, `ColorMap` and `Repeat` are used. Textures are projected from three sides (triplanar), so they don't stretch on cliffs. A block can blend up to 4 materials. Changing a Material's properties updates the voxels that use it right away.

Voxels without a material are drawn in a gray-brown rock color.

## VoxelChunk

A shape to draw. Inherits from [BaseInstance](instance.md#baseinstance). Make one with `VoxelService:NewChunk`, or with `Instance.new("VoxelChunk")`.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Position | [Vector3](datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | Center of the chunk. |
| Size | [Vector3](datatypes.md#vector3) | `Vector3.new(16, 16, 16)` | Size of the chunk in studs. |
| Shape | [Enum.VoxelShape](enums.md#voxelshape) | `Block` | `Block`, `Ball`, `Cylinder` (along Y), `Wedge` or `Terrain`. |
| Smoothness | `number` | `0.25` | 0 to 1. Rounds corners. For `Terrain` it makes hills smoother. It also blends the chunk into voxels that are already drawn. |
| Jaggedness | `number` | `0` | 0 to 1. Adds rocky noise to the surface. |
| Seed | `number` | `1` | Changes the noise of `Terrain` and `Jaggedness`. |
| Material | [Material](world.md#material)`?` | `nil` | The chunk's material. |
| CanCollide | `boolean` | `true` | When `false`, these voxels have no collision. Use it for water. |

`Terrain` fills the box from the bottom up to a noisy height, giving hills inside the chunk's bounds.

### Methods

#### Draw

`Draw(): ()`

Draws this chunk into the VoxelService it is inside. Same as `VoxelService:Draw(chunk)`. It yields until the field is updated.

## WaveModifier

Makes a chunk's surface move like water. Put it inside a [VoxelChunk](#voxelchunk) before drawing. Inherits from `VoxelModifier`.

The waves are calculated on the GPU, so they cost nothing on the CPU and never rebuild meshes. Shadows follow the waves. Collision uses the flat surface.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Turns the waves off. Drawn water stays water and goes calm. A chunk drawn without an enabled WaveModifier is not water. |
| Amplitude | `number` | `0.5` | Wave height in studs. |
| Wavelength | `number` | `12` | Distance between the main wave's crests in studs. |
| Speed | `number` | `4` | How fast the main wave moves, in studs per second. |
| Direction | [Vector3](datatypes.md#vector3) | `Vector3.new(1, 0, 0)` | Direction the waves travel. Only X and Z are used. |
| Choppiness | `number` | `0.6` | 0 to 1. At 0 the waves are smooth and round. Higher values pull the water toward the crests, giving sharp peaks and wide flat troughs like real sea. |
| Detail | `number` | `8` | 1 to 8. How many waves are mixed. `1` is one clean wave. Each extra wave is shorter, slower and turned a little away from `Direction`, so `8` gives a natural, never-repeating sea. |

Changing a WaveModifier updates drawn water right away, so you can tween a calm sea into a storm. Floating parts and [GetWaterLevel](services/VoxelService.md#getwaterlevel) use exactly the same waves that are drawn.

```lua
local TweenService = game:GetService("TweenService")
local swell = sea.WaveModifier
TweenService:Create(swell, 6, { Amplitude = 3.5, Wavelength = 90, Speed = 19, Choppiness = 1 }):Play()
```

### Simple to complex waves

- **One simple wave:** `Detail = 1` and `Choppiness = 0`.
- **Realistic sea:** the defaults, with a large `Wavelength` and `Amplitude` for big swells, for example `Amplitude = 2`, `Wavelength = 64`, `Speed = 15`, `Choppiness = 0.85`.
- **Your own mix:** put several WaveModifiers in one chunk, or list them in [VoxelGraph:Waves](#waves). Each one is a layer: a long swell plus short wind chop from another direction, for example.

A chunk holds up to 16 waves in total (a modifier with `Detail = 8` uses 8). Waves shorter than 3 voxels fade out because the voxel mesh can't show them.

## Water

A chunk with a WaveModifier, or with waves from [VoxelGraph:Waves](#waves), is water. Set its `CanCollide` to `false` so parts go into it instead of landing on top.

- Parts with a [PhysicsObject](world.md#physicsobject) float, bob and tilt with the waves (see [Floating](world.md#floating)).
- A part that drops in fast fires [VoxelService.Splash](services/VoxelService.md#splash) with the hit position and speed. Use it to spawn spray.
- Floating parts leave foam where they touch the water. Moving parts leave a wake: a white trail behind them that spreads and fades over a few seconds, and two thin lines that spread out from the front at the angle real boat wakes have. Splashes leave a ring of foam.
- Steep, breaking crests get whitecaps; the rougher the sea, the more of them.
- Foam gathers wherever water meets land: beaches, cliffs and rocks sticking out of the sea. It surges each time a wave crest reaches the shore, so bigger waves give more surf.
- Deep water is dark, and wave crests glow where sunlight passes through them. Use a dark `Color` on the water's Material for open ocean.

Foam is simulated on the CPU in a 192 by 192 stud area around the camera and fades out toward its edge. Add your own with [AddFoam](services/VoxelService.md#addfoam) (explosions, a waterfall, a jumping fish) and read it with [GetFoam](services/VoxelService.md#getfoam). Code shaders on parts can read the same foam with [`shade_water_disturbance`](../shaders.md#helpers), so a water shader on a box can show the same wakes.

```lua
local VoxelService = game:GetService("VoxelService")
VoxelService.Splash:BindAction("spray", function(part, position, speed)
	VoxelService:AddFoam(position, 3 + speed * 0.2, 1)
end)
```

## BladeModifier

Grows grass or other blades on a chunk's surface. Put it inside a [VoxelChunk](#voxelchunk) before drawing, or tie it to one layer with [VoxelGraph:Blades](#blades). Inherits from `VoxelModifier`.

Blades are placed on background threads when voxels are meshed, and drawn in batches per block. Blades sway in [Workspace.Wind](services/Workspace.md#properties) and bend away from nearby parts, all on the GPU. They cast shadows. Far away there are fewer, wider blades, and past `DrawDistance` there are none.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Hides the blades. |
| Density | `number` | `6` | Blades per square stud (0 to 64). |
| Height | `number` | `1.2` | Blade height in studs. |
| HeightVariation | `number` | `0.4` | 0 to 1. How much shorter some blades are. |
| Width | `number` | `0.09` | Blade width in studs. |
| Style | [Enum.BladeStyle](enums.md#bladestyle) | `Blade` | `Blade` is a tapered 3D blade. `Flat` is one flat card. `Cross` is two crossed cards. |
| MaxSlope | `number` | `45` | Steepest surface in degrees that grows blades. |
| Seed | `number` | `1` | Changes where blades grow. |
| Color | [Color3](datatypes.md#color3) | dark green | Color at the base. |
| TipColor | [Color3](datatypes.md#color3) | light green | Color at the tip. |
| ColorVariation | `number` | `0.25` | 0 to 1. Random color change per blade. |
| Material | [Material](world.md#material)`?` | `nil` | Its `ColorMap` is drawn on the blades or cards. Use it for flower or leaf cards. |
| AffectedByWind | `boolean` | `true` | Whether blades follow `Workspace.Wind`. They always sway a little. |
| Stiffness | `number` | `0.5` | 0 to 1. Stiffer blades bend less in wind. |
| BendAroundParts | `boolean` | `true` | Blades bend away from the 16 nearest small parts (up to 48 studs across). |
| LodDistance | `number` | `60` | Full density up to this many studs from the camera. |
| DrawDistance | `number` | `180` | No blades beyond this distance. |

Changing `Density` or `Seed` re-places the blades. The other properties apply right away.

### Custom blade shaders

Put a [Shadable](world.md#shadable) inside a BladeModifier to draw its blades with your own [shader](../shaders.md). The blades keep their sway, wind and bending around parts; the shader only decides how the surface looks. In the shader:

- `input.uv.y` goes from 0 at the root to 1 at the tip, and `input.uv.x` across the blade.
- `input.color` is the BladeModifier's `Color` times the Shadable's `Color`.
- The Shadable's shader parameters and textures work as usual, so you can change them while the game runs (for seasons, say).

Disable or remove the Shadable to go back to the normal blades.

```lua
local glow = Instance.new("Shadable")
glow.Shader = game:GetService("AssetService"):GetAsset("shaders/GlowGrass.shadcode")
glow.Parent = grassBlades
glow:SetParameter("Tip", Color3.fromRGB(120, 255, 200))
```

```wgsl
@parameter("Tip") 0.5, 1.0, 0.8
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let t = input.uv.y;
    out.color = mix(input.color, parameter("Tip").rgb, t * t);
    out.emissive = parameter("Tip").rgb * t * t * 2.0;
    return out;
}
```

```lua
local grassBlades = Instance.new("BladeModifier")
grassBlades.Density = 10
grassBlades.Height = 1.4
grassBlades.Parent = hill
graph:Blades(hill, grassBlades, { Material = grass })
workspace.Wind = Vector3.new(25, 0, 10)
```

## VoxelGraph

Describes how chunks connect and which materials go where. Inherits from [BaseInstance](instance.md#baseinstance). Make one with `VoxelService:NewGraph()`.

Drawing a graph draws all its chunks at once. Linked chunks melt into each other over the blend distance, and their materials mix with a natural, noisy edge.

### Methods

#### Add

`Add(chunk: VoxelChunk): ()`

Adds a chunk to the graph without linking it.

#### Link

`Link(a: VoxelChunk, b: VoxelChunk, blend: number?): ()`

Smoothly joins two chunks. `blend` is the size of the join in studs (default 2). Linking adds both chunks to the graph.

#### Unlink

`Unlink(a: VoxelChunk, b: VoxelChunk): ()`

Removes a link.

#### Layer

`Layer(chunk: VoxelChunk, material: Material, rules: { ... }?): ()`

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

#### Blades

`Blades(chunk: VoxelChunk, blades: BladeModifier, rules: { Material: Material? }?): ()`

Grows `blades` on `chunk`. With `Material`, only voxels of that layer get blades, for example only the grass layer of a hill. A chunk with graph blade rules ignores BladeModifiers inside it.

#### Waves

`Waves(chunk: VoxelChunk, waves: { WaveModifier | WaveLayer }): ()`

Sets the waves of `chunk` in this graph and makes it water. Each entry is a layer: a [WaveModifier](#wavemodifier) (it can live anywhere, and changes to it show up right away) or a table with the same fields. Tables are fixed when you call `Waves`. Calling it again for the same chunk replaces its list. A chunk with graph waves ignores the WaveModifiers inside it.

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

#### ClearWaves

`ClearWaves(chunk: VoxelChunk?): ()`

Removes the graph waves of one chunk, or of every chunk when `chunk` is `nil`. Those chunks use their own WaveModifiers again on the next draw.

#### ClearLayers

`ClearLayers(chunk: VoxelChunk?): ()`

Removes the layers of one chunk, or all layers when `chunk` is `nil`.

#### GetChunks

`GetChunks(): { VoxelChunk }`

Returns the chunks in the graph.

#### Draw

`Draw(): ()`

Draws the graph. Same as `VoxelService:Draw(graph)`.

## Changing voxels at runtime

`Warp`, `Smooth` and `Remove` change voxels while the game runs. They yield until the field is updated, and the meshes rebuild a moment later.

```lua
local VoxelService = game:GetService("VoxelService")
local mouse = game:GetService("UserInputService"):GetMouse()

mouse.Button1Down:BindAction("dig", function()
	VoxelService:Warp(mouse.Hit.Position, 4, -3)
end)
```

## Raycasts

`workspace:Raycast` hits voxels. The result's `Instance` is VoxelService and `Material` is the voxel's Material. Put VoxelService in the filter list to skip voxels.
