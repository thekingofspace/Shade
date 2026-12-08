# Terrain graphs

Terrain graphs build voxel terrain from a node graph instead of code. You wire noise, shapes, erosion, masks, materials, water and grass together in Studio's terrain graph editor, save it as a `.shadterrain` asset, and a [TerrainGenerator](api/classes/TerrainGenerator.md) evaluates it into the game's [VoxelService](api/voxels.md) field.

The code-driven voxel API (`VoxelService:NewChunk`, `NewGraph`, `Draw`, `VoxelGraph:Link/Layer/Blades/Waves`, `VoxelChunk`, `WaveModifier`, `BladeModifier`) is unchanged. Both write the same field, so meshing, collision, raycasts, water, waves, foam, buoyancy, grass and `GetWaterLevel` work on generated terrain, and scripts can still `Warp`, `Smooth` and `Remove` it.

## Quick start

1. In the Assets panel, right-click **Assets** (or a folder) and pick **New Terrain Graph** › a template: *Blank*, *Rolling Hills*, *Island* or *Mountains*. The editor opens.
2. Insert a **TerrainGenerator** (Insert › Voxels) into Workspace.
3. Press its **Graph** property and click the `.shadterrain` file in the Assets panel.
4. The terrain appears in the viewport. Edit the graph or the generator's properties and it regenerates after a short pause.
5. Press Play: the generator builds the terrain again in the play session (voxels are never saved; the graph is).

## The editor

The editor is a node canvas like the shader and sound graph editors. See [Graph editors](studio.md#graph-editors) for navigation, selection and comment boxes.

- Right-click the canvas, or drop a wire on empty space, to open the node palette. Nodes are grouped (Inputs, Noise, Math, Vector, Shapes, Transform, Landforms, Erosion, Masks, Materials, Water, Grass, Output) and searchable; hover a node for its help.
- Pin colours show types: blue numbers, yellow vectors, pink colours, grey "number or vector", brown materials, cyan water, teal waves, violet water looks, green grass. A white ring marks inputs that must be the same everywhere (a value, Constant or Parameter).
- Unconnected inputs have inline editors. Noise nodes get a random Seed when you add them, so two noises are never accidentally identical.
- The graph compiles on a worker 250 ms after each change. Errors (cycles, type mismatches, a missing Terrain Output, per-point values on constant inputs, 3D heights fed to 2D erosion) turn the node red and show the message on it, in the status bar and in the Output.
- While you edit, the unsaved graph drives every TerrainGenerator that uses the file, so the scene previews it live. Closing without saving goes back to the saved file. **Save** writes it.
- **Generate** regenerates those generators now; **Clear** removes their terrain.
- The side panel shows a top-down preview (height-shaded, material colours, water tinted by depth) computed off-thread for the first generator's Size and Seed, the graph's parameters (changing them sets them on the generators, with undo), and warnings.

## TerrainGenerator

| Property | Meaning |
| --- | --- |
| Graph | The `.shadterrain` asset. |
| Seed | Seeds every noise node. Same seed, same terrain. |
| Enabled | Keep the terrain generated automatically (Studio edit mode, Play and published games). |
| Mode | `Region`: the `CFrame`/`Size` box. `Streaming`: columns within `StreamingRadius` of the focus, between the box's bottom and top. |
| CFrame | The graph's origin. Only the position and yaw are used. |
| Size | Region size in studs (only `Y` in Streaming mode). Terrain is clipped to it. |
| StreamingRadius, UnloadRadius | Generate within, drop beyond, in studs. |
| FocusPart | What streaming follows; empty means the camera. |

Generation is split into 16³-voxel blocks. Blocks are evaluated in parallel on worker threads (nearest to the camera first), then written into the field under a short write lock; the frame is never blocked. Each generator owns the blocks it wrote: regenerating replaces them, `Clear` removes them, deleting the generator removes them.

Parameter values set in the Properties panel's **Terrain Parameters** section (or with `SetParameter`) are saved with the scene.

```lua
local terrain = workspace.Terrain

terrain.Progress:BindAction("log", function(done, total)
	print(("terrain %d / %d"):format(done, total))
end)

terrain:SetParameter("SeaLevel", 4)
terrain:SetParameter("Ground", workspace.Materials.Sand)
local blocks = terrain:GenerateAsync()
print("generated", blocks, "blocks")

terrain:GenerateRegionAsync(CFrame.new(600, 0, 0), Vector3.new(256, 96, 256))
terrain:Clear()
```

## How a graph is evaluated

- Every point has a position in the generator's space (`Position`, `Height`). **Density** at the Terrain Output is a signed distance in studs: negative is solid. `Heightfield` turns a 2D height into a density (`y - height`).
- The compiler sorts every value into *constant* (computed once per generation: constants, Parameters, Seed and maths on them), *2D* (depends on X and Z only: evaluated once per column, 256 per block) or *3D* (evaluated per voxel, 4096 per block). 2D noise, landforms and erosion are therefore cheap; 3D noise (Dimensions = 3D, caves, overhangs) costs per voxel. The editor's status bar shows the number of per-voxel steps.
- Nodes that need neighbours (`Slope`, `Curvature`, `Layer Rules`, rivers and canyons) evaluate their input again at offset points. On a heightfield this stays 2D; on 3D densities it multiplies their cost.
- `Translate`, `Rotate`, `Scale`, `Twist`, `Bend`, `Repeat`, `Mirror` and `Warp` evaluate their Shape input at a transformed position.
- Erosion, `Blur Height`, `Lake` and `River` smoothing work on a heightmap: 64-cell tiles at `CellSize` studs plus a margin, computed once per generation and cached. Thermal and hydraulic erosion and blur have a margin as wide as their reach, so tiles match exactly. Lake basins are filled within a 64-cell margin, so basins much larger than that can step at tile edges.
- Identical sub-graphs are computed once, constant maths is folded, and blocks with no surface within 4 voxels skip the material and water work.

## Materials

A `Material` node either names a [Material](api/classes/Material.md) instance (looked up under the generator, then VoxelService, then anywhere in the game) or, with an empty Name, uses its own Color, Roughness, Metalness, ColorMap and Repeat. Material values flow through `Material Layer`, `Layer Rules` (the exact rules of `VoxelGraph:Layer`: height, slope, depth, blend), `Biome Blend`, `Material By Noise` and `Select Material` into the Terrain Output. A block blends up to four materials, like the rest of the voxel system.

## Water

Water nodes make *water bodies*. Each body becomes a water palette entry (no collision, waves, buoyancy, foam, `GetWaterLevel`).

- **Ocean**: water up to `Level` wherever the terrain is lower.
- **Lake**: fills basins of a 2D height up to their rim (never above `MaxLevel`, at least `MinDepth` deep).
- **River**: carves a channel along the zero line of `Path` (built-in noise by default) with sloped banks and fills it; its surface follows the smoothed land, so it flows downhill. `Flow` gives the downstream direction.
- **Waterfall**: a falling sheet of water. **Water Volume**: fill any shape. **Combine Water** merges bodies.
- **Wave Layer** has every WaveModifier field (Amplitude, Wavelength, Speed, Direction, Choppiness, Detail, Phase); **Combine Waves** stacks layers (16 wave trains per body; Detail counts trains).
- **Water Look** controls the renderer: `ShallowColor` → `DeepColor` over `Clarity` studs of depth (depth is measured down to the ground when the block is meshed), `Whitecaps`, `ShoreFoam` (also scales the shoreline foam stamps), `Ripples`, `Scatter` (sun through crests), `Reflectance` and `FoamColor`. Water without a Look renders exactly as before.
- **Foam Settings** sets the global foam `Decay` (seconds) and `Spread`.

## Grass

A `Grass` node is one grass type with every BladeModifier setting: Density, Height, HeightVariation, Width, Style (Blade, Flat, Cross), MaxSlope, Seed, Color, TipColor, ColorVariation, Material (named, for a texture), AffectedByWind, Stiffness, BendAroundParts, LodDistance, DrawDistance. Three inputs vary per blade: **Mask** (where it grows, 0..1, e.g. a slope mask times a noise mask), **HeightScale** and **Tint** (multiplies the blade colour, e.g. a Lerp between two colours by noise for flowers). Up to 8 layers per terrain (four Grass pins on the output, each taking a `Combine Grass` of four).

Blade positions are scattered on the mesh at the layer's Density, then each candidate evaluates the grass inputs at its own position on the meshing worker and is kept with probability Mask. Changing grass settings regenerates the terrain.

## Parameters

`Parameter`, `Vector Parameter`, `Color Parameter`, `Bool Parameter` and `Material Parameter` nodes expose values by name. Set them in the generator's Properties (Terrain Parameters), in the editor's side panel, or from scripts with `SetParameter`. Material parameters take a Material instance or its name.

## Starter graphs

`docs/examples/terrain/` holds the three templates as files (regenerate them with `cargo run -p shade_core --example terrain_templates`):

- **RollingHills**: blurred FBM hills; rock on slopes, still lakes in the hollows (Lake with a Water Look and ripples) ringed by sand from a blurred copy of the lake mask, dirt below; short grass, tall grass in noisy tufts with per-blade height, and flowers (Cross style) tinted pink to yellow by noise.
- **Island**: a domain-warped radial island with a Mountain, Beach flattening, an Ocean with a long swell and a crossing chop, turquoise-to-navy water with strong whitecaps and surf, wet sand below the waterline, lawn grass and dune reeds, and Foam Settings.
- **Mountains**: ridged multifractal peaks with thermal erosion; one FBM path drives both a Canyon (its Mask flattens a valley floor with Min + Lerp) and a River in that valley with sloped banks and fast choppy water; cave tunnels kept at least 3 studs below the surface (Max with the ground + 3, then Subtract Shape); Layer Rules for meadows and snow caps; gravel river beds; alpine grass that grows only on the Alpine material (Material Mask) with a noise tint.

## Performance

Measured with `cargo test -p shade_core --lib voxel::terrain::tests::generation_benchmark -- --ignored --nocapture` on a 16-thread desktop while other builds were running (so the ranges are wide). A 512 × 128 × 512-stud region is 11 560 blocks with the margin:

| Template | Region | Per block (one thread) | Streaming radius 256 over a 352-stud walk (16 280 blocks) |
| --- | --- | --- | --- |
| Rolling Hills | 1.0–1.7 s | 1.4 ms | 1.5–2.6 s |
| Island | 1.6–2.6 s | 2.5 ms | 2.4–4.0 s |
| Mountains | 2.6–3.6 s | 2.6 ms | 3.8–7.4 s |

In Studio's Play, a Streaming generator with radius 200 caught up within 0.2–0.27 s after each 40-stud camera move. Blocks with no surface within 4 voxels skip the material and water work, and solid blocks of one density and material are stored as a single value (32 % of the solid blocks of Rolling Hills, 24 % of Island, 8 % of Mountains).

## Limits

- Only the generator's position and yaw are used; pitch and roll are ignored.
- Overlapping generators overwrite each other per block; `VoxelService:Draw` edits made inside a generator's region are replaced when it regenerates.
- Region nodes cache tiles per generation; lake basins larger than about 64 cells can show steps at tile edges.
- Water bodies, waves and water looks are per body, not per voxel. Grass Tint, HeightScale and Mask are per blade; the other grass settings are per layer. A Shadable can't restyle graph grass.
- Rivers follow a smoothed copy of the ground, so very rough ground under a river can leave small steps between water and bank.
- Waterfalls are placed by hand; rivers don't turn into waterfalls by themselves (steep rivers become steep water ramps).

## Node reference

Every node with its inputs (with defaults), outputs and settings. "(constant)" inputs must be the same everywhere: a value, a Constant, a Parameter or maths on those.

### Output

#### Terrain Output node

The finished terrain. Density is a signed distance in studs (negative = solid). Material colours the solid part, Water fills where the terrain is air, and up to four Grass layers grow on top.

| Input | Type | Default |
| --- | --- | --- |
| Density | Number | 1000 |
| Material | Material | none |
| Water | Water | none |
| Grass1 | Grass | none |
| Grass2 | Grass | none |
| Grass3 | Grass | none |
| Grass4 | Grass | none |

#### Foam Settings node

Global foam tuning for every water body: Decay is how many seconds foam takes to fade, Spread how fast it diffuses. The first generator with this node sets them.

| Input | Type | Default |
| --- | --- | --- |
| Decay | Number (constant) | 4 |
| Spread | Number (constant) | 3 |

### Inputs

#### Position node

The point being generated, in the generator's space (its CFrame position and yaw). Y is height above the generator.

Outputs: Position (Vector), X (Number), Y (Number), Z (Number).

#### Height node

The Y coordinate of the point being generated (studs above the generator's CFrame).

Outputs: Height (Number).

#### Seed node

The generator's Seed property as a number, for custom hashing.

Outputs: Seed (Number).

#### Constant node

A fixed number.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number (constant) | 0 |

Outputs: Value (Number).

#### Constant Vector node

A fixed vector.

| Input | Type | Default |
| --- | --- | --- |
| Vector | Vector (constant) | (0, 0, 0) |

Outputs: Vector (Vector).

#### Constant Color node

A fixed colour.

| Input | Type | Default |
| --- | --- | --- |
| Color | Color (constant) | (1, 1, 1) |

Outputs: Color (Color).

#### Parameter node

A number scripts and the Properties panel can change with SetParameter(Name, value). Default is used until then.

| Input | Type | Default |
| --- | --- | --- |
| Default | Number (constant) | 0 |

Outputs: Value (Number).

Settings: Name (text).

#### Vector Parameter node

A Vector3 parameter (SetParameter with a Vector3).

| Input | Type | Default |
| --- | --- | --- |
| Default | Vector (constant) | (0, 0, 0) |

Outputs: Vector (Vector).

Settings: Name (text).

#### Color Parameter node

A Color3 parameter (SetParameter with a Color3).

| Input | Type | Default |
| --- | --- | --- |
| Default | Color (constant) | (1, 1, 1) |

Outputs: Color (Color).

Settings: Name (text).

#### Bool Parameter node

A true/false parameter, 1 or 0 in the graph.

| Input | Type | Default |
| --- | --- | --- |
| Default | Number (constant) | 1 |

Outputs: Value (Number).

Settings: Name (text).

#### Material Parameter node

A material scripts can swap with SetParameter(Name, materialInstance); Default is used until then.

| Input | Type | Default |
| --- | --- | --- |
| Default | Material | none |

Outputs: Material (Material).

Settings: Name (text).

#### Curve node

Remaps Value through a curve: Value is mapped from [InMin, InMax] to 0..1, looked up on the curve's keypoints (time, value) and returned.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number | 0 |
| InMin | Number (constant) | 0 |
| InMax | Number (constant) | 1 |

Outputs: Value (Number).

Settings: Curve (keypoints), Smooth (on/off, default on).

#### Heightmap node

Samples an image from assets as a heightmap. Scale is the image width in studs, Offset moves it (X/Z), Height scales the 0..1 value and Base is added.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Scale | Number | 512 |
| Offset | Vector (constant) | (0, 0, 0) |
| Height | Number | 64 |
| Base | Number | 0 |

Outputs: Height (Number), Value (Number).

Settings: Image (image asset), Wrap (Clamp / Repeat), Channel (Luminance / Red / Green / Blue / Alpha).

### Noise

#### Perlin Noise node

Gradient noise in -1..1. Scale is the feature size in studs; 3D also varies with height (caves).

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Scale | Number | 64 |
| Seed | Number (constant) | 0 |

Outputs: Value (Number).

Settings: Dimensions (2D / 3D).

#### Simplex Noise node

Simplex gradient noise in -1..1, smoother and less grid-aligned than Perlin.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Scale | Number | 64 |
| Seed | Number (constant) | 0 |

Outputs: Value (Number).

Settings: Dimensions (2D / 3D).

#### Value Noise node

Blocky interpolated random values in -1..1.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Scale | Number | 64 |
| Seed | Number (constant) | 0 |

Outputs: Value (Number).

Settings: Dimensions (2D / 3D).

#### White Noise node

An independent random number in 0..1 for every point (good for scattering and dithering).

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Seed | Number (constant) | 0 |

Outputs: Value (Number).

#### Worley Noise node

Cellular noise. F1 is the distance to the nearest cell point, F2 to the second, Edge = F2 - F1 (0 on cell borders), Cell a random 0..1 per cell. Distances are in cells.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Scale | Number | 64 |
| Jitter | Number (constant) | 1 |
| Seed | Number (constant) | 0 |

Outputs: F1 (Number), F2 (Number), Edge (Number), Cell (Number).

Settings: Dimensions (2D / 3D).

#### FBM node

Fractal Brownian motion: Octaves layers of the Base noise, each Lacunarity times finer and Gain times weaker. -1..1.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Scale | Number | 64 |
| Octaves | Number (constant) | 5 |
| Lacunarity | Number (constant) | 2 |
| Gain | Number (constant) | 0.5 |
| Seed | Number (constant) | 0 |

Outputs: Value (Number).

Settings: Base (Perlin / Simplex / Value), Dimensions (2D / 3D).

#### Ridged Multifractal node

Sharp mountain ridges: inverted absolute noise, each octave weighted by the previous. 0..1; Sharpness sharpens the crests.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Scale | Number | 64 |
| Octaves | Number (constant) | 5 |
| Lacunarity | Number (constant) | 2 |
| Gain | Number (constant) | 0.5 |
| Sharpness | Number (constant) | 2 |
| Seed | Number (constant) | 0 |

Outputs: Value (Number).

Settings: Base (Perlin / Simplex / Value), Dimensions (2D / 3D).

#### Billow node

Puffy rounded hills: absolute-value fractal noise in -1..1.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Scale | Number | 64 |
| Octaves | Number (constant) | 5 |
| Lacunarity | Number (constant) | 2 |
| Gain | Number (constant) | 0.5 |
| Seed | Number (constant) | 0 |

Outputs: Value (Number).

Settings: Base (Perlin / Simplex / Value), Dimensions (2D / 3D).

#### Turbulence node

Sum of absolute noise octaves in 0..1, creased and cloud-like.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Scale | Number | 64 |
| Octaves | Number (constant) | 5 |
| Lacunarity | Number (constant) | 2 |
| Gain | Number (constant) | 0.5 |
| Seed | Number (constant) | 0 |

Outputs: Value (Number).

Settings: Base (Perlin / Simplex / Value), Dimensions (2D / 3D).

#### Domain Warp node

Offsets Position by fractal noise of Strength studs. Feed the result into another node's Position for swirling, eroded-looking shapes.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Strength | Number | 16 |
| Scale | Number | 64 |
| Octaves | Number (constant) | 3 |
| Seed | Number (constant) | 0 |

Outputs: Position (Vector).

Settings: Dimensions (2D / 3D).

#### Voronoi Regions node

Splits the world into cells for biomes. Index is the cell's biome (0..Count-1), Neighbor the biome across the nearest border, Edge the distance to that border in studs, Blend 0..1 rising towards the border.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Scale | Number | 256 |
| Count | Number (constant) | 4 |
| Blend | Number | 24 |
| Jitter | Number (constant) | 1 |
| Seed | Number (constant) | 0 |

Outputs: Index (Number), Neighbor (Number), Edge (Number), Blend (Number), Cell (Number).

### Math

#### Add node

A + B (numbers or vectors).

| Input | Type | Default |
| --- | --- | --- |
| A | Number or Vector | 0 |
| B | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### Subtract node

A - B (numbers or vectors).

| Input | Type | Default |
| --- | --- | --- |
| A | Number or Vector | 0 |
| B | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### Multiply node

A × B (numbers or vectors, per component).

| Input | Type | Default |
| --- | --- | --- |
| A | Number or Vector | 1 |
| B | Number or Vector | 1 |

Outputs: Result (Number or Vector).

#### Divide node

A ÷ B; dividing by zero gives 0.

| Input | Type | Default |
| --- | --- | --- |
| A | Number or Vector | 1 |
| B | Number or Vector | 1 |

Outputs: Result (Number or Vector).

#### Min node

The smaller of A and B (a hard union of two shapes).

| Input | Type | Default |
| --- | --- | --- |
| A | Number or Vector | 0 |
| B | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### Max node

The larger of A and B (a hard intersection of two shapes).

| Input | Type | Default |
| --- | --- | --- |
| A | Number or Vector | 0 |
| B | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### Power node

A raised to B (sign kept for negative A).

| Input | Type | Default |
| --- | --- | --- |
| A | Number or Vector | 1 |
| B | Number or Vector | 2 |

Outputs: Result (Number or Vector).

#### Modulo node

A modulo B, always positive.

| Input | Type | Default |
| --- | --- | --- |
| A | Number or Vector | 0 |
| B | Number or Vector | 1 |

Outputs: Result (Number or Vector).

#### Abs node

Absolute value.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### Negate node

-Value.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### One Minus node

1 - Value (inverts a 0..1 mask).

| Input | Type | Default |
| --- | --- | --- |
| Value | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### Sqrt node

Square root (negative values give 0).

| Input | Type | Default |
| --- | --- | --- |
| Value | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### Exp node

e raised to Value.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### Sin node

Sine of Value (radians).

| Input | Type | Default |
| --- | --- | --- |
| Value | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### Cos node

Cosine of Value (radians).

| Input | Type | Default |
| --- | --- | --- |
| Value | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### Floor node

Rounds down.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### Fract node

Value - Floor(Value).

| Input | Type | Default |
| --- | --- | --- |
| Value | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### Round node

Rounds to the nearest whole number.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### Sign node

-1, 0 or 1.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### Clamp node

Keeps Value between Min and Max.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number or Vector | 0 |
| Min | Number or Vector | 0 |
| Max | Number or Vector | 1 |

Outputs: Result (Number or Vector).

#### Saturate node

Clamps to 0..1.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### Lerp node

Blends from A (T = 0) to B (T = 1).

| Input | Type | Default |
| --- | --- | --- |
| A | Number or Vector | 0 |
| B | Number or Vector | 1 |
| T | Number or Vector | 0.5 |

Outputs: Result (Number or Vector).

#### Smoothstep node

0 below Edge0, 1 above Edge1, a smooth S-curve between.

| Input | Type | Default |
| --- | --- | --- |
| Edge0 | Number | 0 |
| Edge1 | Number | 1 |
| Value | Number | 0.5 |

Outputs: Result (Number).

#### Remap node

Maps Value from [InMin, InMax] to [OutMin, OutMax]; Clamp keeps the result inside.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number | 0 |
| InMin | Number | -1 |
| InMax | Number | 1 |
| OutMin | Number | 0 |
| OutMax | Number | 1 |

Outputs: Result (Number).

Settings: Clamp (on/off, default on).

#### Step node

1 when Value ≥ Edge, else 0.

| Input | Type | Default |
| --- | --- | --- |
| Edge | Number | 0 |
| Value | Number | 0 |

Outputs: Result (Number).

#### Select node

If: A when Condition > 0.5, otherwise B.

| Input | Type | Default |
| --- | --- | --- |
| Condition | Number | 1 |
| A | Number or Vector | 1 |
| B | Number or Vector | 0 |

Outputs: Result (Number or Vector).

#### Compare node

1 when A compares true against B (Equal uses Tolerance), else 0.

| Input | Type | Default |
| --- | --- | --- |
| A | Number | 0 |
| B | Number | 0 |
| Tolerance | Number | 0.001 |

Outputs: Result (Number).

Settings: Operation (Greater / Less / GreaterOrEqual / LessOrEqual / Equal / NotEqual).

#### Terrace node

Steps Value into flat terraces Step apart; Sharpness 0 is smooth, 1 is hard steps.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number | 0 |
| Step | Number | 8 |
| Sharpness | Number | 0.8 |
| Offset | Number | 0 |

Outputs: Result (Number).

#### Quantize node

Rounds Value down to a multiple of Step.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number | 0 |
| Step | Number | 1 |

Outputs: Result (Number).

#### Smooth Min node

Polynomial smooth minimum: blends A and B over Smoothness (a soft union).

| Input | Type | Default |
| --- | --- | --- |
| A | Number | 0 |
| B | Number | 0 |
| Smoothness | Number | 4 |

Outputs: Result (Number).

#### Smooth Max node

Smooth maximum of A and B (a soft intersection).

| Input | Type | Default |
| --- | --- | --- |
| A | Number | 0 |
| B | Number | 0 |
| Smoothness | Number | 4 |

Outputs: Result (Number).

### Vector

#### Split Vector node

Splits a vector into X, Y and Z.

| Input | Type | Default |
| --- | --- | --- |
| Vector | Vector | (0, 0, 0) |

Outputs: X (Number), Y (Number), Z (Number).

#### Combine Vector node

Builds a vector from X, Y and Z.

| Input | Type | Default |
| --- | --- | --- |
| X | Number | 0 |
| Y | Number | 0 |
| Z | Number | 0 |

Outputs: Vector (Vector).

#### Combine Color node

Builds a colour from R, G, B (0..1).

| Input | Type | Default |
| --- | --- | --- |
| R | Number | 1 |
| G | Number | 1 |
| B | Number | 1 |

Outputs: Color (Color).

#### Length node

The length of a vector.

| Input | Type | Default |
| --- | --- | --- |
| Vector | Vector | (0, 0, 0) |

Outputs: Result (Number).

#### Distance node

The distance between A and B.

| Input | Type | Default |
| --- | --- | --- |
| A | Vector | (0, 0, 0) |
| B | Vector | (0, 0, 0) |

Outputs: Result (Number).

#### Dot node

The dot product of A and B.

| Input | Type | Default |
| --- | --- | --- |
| A | Vector | (0, 1, 0) |
| B | Vector | (0, 1, 0) |

Outputs: Result (Number).

#### Cross node

The cross product of A and B.

| Input | Type | Default |
| --- | --- | --- |
| A | Vector | (1, 0, 0) |
| B | Vector | (0, 1, 0) |

Outputs: Vector (Vector).

#### Normalize node

The vector scaled to length 1.

| Input | Type | Default |
| --- | --- | --- |
| Vector | Vector | (0, 1, 0) |

Outputs: Vector (Vector).

### Shapes

#### Heightfield node

Turns a 2D Height (studs) into solid ground: everything below Height is solid.

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| Position | Vector | the point |

Outputs: Shape (Number).

#### Plane node

Solid below a plane through Height along Normal.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Height | Number | 0 |
| Normal | Vector | (0, 1, 0) |

Outputs: Shape (Number).

#### Sphere node

A ball of Radius around Center.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Center | Vector | (0, 0, 0) |
| Radius | Number | 16 |

Outputs: Shape (Number).

#### Box node

A box of Size around Center with rounded edges.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Center | Vector | (0, 0, 0) |
| Size | Vector | (32, 32, 32) |
| Rounding | Number | 0 |

Outputs: Shape (Number).

#### Cylinder node

An upright cylinder of Radius and Height centred on Center.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Center | Vector | (0, 0, 0) |
| Radius | Number | 16 |
| Height | Number | 32 |
| Rounding | Number | 0 |

Outputs: Shape (Number).

#### Capsule node

A tube of Radius from A to B with round ends.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| A | Vector | (0, 0, 0) |
| B | Vector | (0, 32, 0) |
| Radius | Number | 8 |

Outputs: Shape (Number).

#### Torus node

A flat ring: Radius from Center to the tube's middle, Thickness the tube radius.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Center | Vector | (0, 0, 0) |
| Radius | Number | 24 |
| Thickness | Number | 6 |

Outputs: Shape (Number).

#### Cone node

An upright cone standing on Center with base Radius and Height.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Center | Vector | (0, 0, 0) |
| Radius | Number | 24 |
| Height | Number | 40 |

Outputs: Shape (Number).

#### Arch node

A natural arch: an elliptical span of Span studs between its feet, Height tall, with a Thickness × Depth cross-section, turned by Yaw degrees.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Center | Vector | (0, 0, 0) |
| Span | Number | 48 |
| Height | Number | 28 |
| Thickness | Number | 7 |
| Depth | Number | 10 |
| Yaw | Number | 0 |

Outputs: Shape (Number).

#### Cave Tunnels node

Winding worm tunnels where two 3D noises cross zero. Negative inside the tunnels: Smooth Subtract it from the ground. Scale sets the spacing, Radius the tunnel radius.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Scale | Number | 96 |
| Radius | Number | 4 |
| Octaves | Number (constant) | 2 |
| Seed | Number (constant) | 0 |

Outputs: Shape (Number).

#### Caverns node

Large 3D noise chambers: negative where the noise is above Threshold. Subtract from the ground for open caverns.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Scale | Number | 80 |
| Threshold | Number | 0.35 |
| Octaves | Number (constant) | 3 |
| Seed | Number (constant) | 0 |

Outputs: Shape (Number).

#### Overhangs node

Pushes a shape around with 3D noise so cliffs lean out into overhangs and arches. Band limits it to heights between Bottom and Top.

| Input | Type | Default |
| --- | --- | --- |
| Shape | Number | 0 |
| Position | Vector | the point |
| Amplitude | Number | 8 |
| Scale | Number | 24 |
| Bottom | Number | -∞ |
| Top | Number | ∞ |
| Seed | Number (constant) | 0 |

Outputs: Shape (Number).

#### Union node

Combines two shapes (Smoothness blends the seam).

| Input | Type | Default |
| --- | --- | --- |
| A | Number | 1000 |
| B | Number | 1000 |
| Smoothness | Number | 0 |

Outputs: Shape (Number).

#### Subtract Shape node

Carves B out of A (Smoothness rounds the cut).

| Input | Type | Default |
| --- | --- | --- |
| A | Number | 1000 |
| B | Number | 1000 |
| Smoothness | Number | 0 |

Outputs: Shape (Number).

#### Intersect node

Keeps only where A and B overlap (Smoothness rounds it).

| Input | Type | Default |
| --- | --- | --- |
| A | Number | 1000 |
| B | Number | 1000 |
| Smoothness | Number | 0 |

Outputs: Shape (Number).

#### Shell node

Hollows a shape into a crust Thickness studs thick.

| Input | Type | Default |
| --- | --- | --- |
| Shape | Number | 0 |
| Thickness | Number | 2 |

Outputs: Shape (Number).

### Transform

#### Translate node

Moves Shape by Offset (Shape is evaluated at Position - Offset).

| Input | Type | Default |
| --- | --- | --- |
| Shape | Number | 1000 |
| Offset | Vector | (0, 0, 0) |

Outputs: Shape (Number).

#### Rotate node

Rotates Shape by Angles (degrees, Y then X then Z) about Pivot.

| Input | Type | Default |
| --- | --- | --- |
| Shape | Number | 1000 |
| Angles | Vector | (0, 0, 0) |
| Pivot | Vector | (0, 0, 0) |

Outputs: Shape (Number).

#### Scale node

Scales Shape by Factor about Pivot (distances scale too).

| Input | Type | Default |
| --- | --- | --- |
| Shape | Number | 1000 |
| Factor | Number | 1 |
| Pivot | Vector | (0, 0, 0) |

Outputs: Shape (Number).

#### Twist node

Twists Shape around the vertical axis through Pivot by Rate degrees per stud of height.

| Input | Type | Default |
| --- | --- | --- |
| Shape | Number | 1000 |
| Rate | Number | 2 |
| Pivot | Vector | (0, 0, 0) |

Outputs: Shape (Number).

#### Bend node

Bends Shape along X by Rate degrees per stud, around Pivot.

| Input | Type | Default |
| --- | --- | --- |
| Shape | Number | 1000 |
| Rate | Number | 1 |
| Pivot | Vector | (0, 0, 0) |

Outputs: Shape (Number).

#### Repeat node

Repeats Shape every Spacing studs on each axis (0 = no repeat). Limit > 0 stops after that many copies each way.

| Input | Type | Default |
| --- | --- | --- |
| Shape | Number | 1000 |
| Spacing | Vector | (64, 0, 64) |
| Limit | Number | 0 |

Outputs: Shape (Number).

#### Mirror node

Mirrors Shape across the plane through Pivot facing Axis.

| Input | Type | Default |
| --- | --- | --- |
| Shape | Number | 1000 |
| Pivot | Vector | (0, 0, 0) |

Outputs: Shape (Number).

Settings: Axis (X / Y / Z).

#### Warp node

Evaluates Shape at a noise-warped position: Strength studs of fractal noise at Scale.

| Input | Type | Default |
| --- | --- | --- |
| Shape | Number | 1000 |
| Strength | Number | 8 |
| Scale | Number | 48 |
| Octaves | Number (constant) | 3 |
| Seed | Number (constant) | 0 |

Outputs: Shape (Number).

Settings: Dimensions (2D / 3D).

### Landforms

#### Mountain node

Adds a mountain to Height: Peak studs tall over Radius, Sharpness > 1 for pointier peaks, Roughness warps its outline.

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| Position | Vector | the point |
| Center | Vector | (0, 0, 0) |
| Radius | Number | 160 |
| Peak | Number | 90 |
| Sharpness | Number | 1.6 |
| Roughness | Number | 0.3 |
| Seed | Number (constant) | 0 |

Outputs: Height (Number).

#### Ridge node

Adds a ridge line from A to B (X/Z) to Height, Peak tall and Width wide.

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| Position | Vector | the point |
| A | Vector | (-100, 0, 0) |
| B | Vector | (100, 0, 0) |
| Width | Number | 48 |
| Peak | Number | 50 |
| Sharpness | Number | 1.4 |

Outputs: Height (Number).

#### Crater node

Punches a crater into Height: a bowl Depth deep inside Radius with a raised Rim of RimWidth (fraction of Radius).

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| Position | Vector | the point |
| Center | Vector | (0, 0, 0) |
| Radius | Number | 48 |
| Depth | Number | 24 |
| Rim | Number | 8 |
| RimWidth | Number | 0.35 |

Outputs: Height (Number).

#### Mesa node

Raises a flat-topped mesa of Radius whose top sits at Top studs; Steepness 1 is a sheer wall, Roughness frays the outline.

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| Position | Vector | the point |
| Center | Vector | (0, 0, 0) |
| Radius | Number | 64 |
| Top | Number | 40 |
| Steepness | Number | 0.85 |
| Roughness | Number | 0.25 |
| Seed | Number (constant) | 0 |

Outputs: Height (Number).

#### Plateau node

Flattens everything above Level into a plateau; Smoothness rounds the edge.

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| Level | Number | 40 |
| Smoothness | Number | 4 |

Outputs: Height (Number).

#### Cliffs node

Turns slopes into stepped cliffs Step studs high; Steepness sets how sheer the cliff faces are and Variation jitters each ledge with noise.

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| Position | Vector | the point |
| Step | Number | 16 |
| Steepness | Number | 0.85 |
| Variation | Number | 4 |
| Seed | Number (constant) | 0 |

Outputs: Height (Number).

#### Canyon node

Carves a winding canyon Depth deep and Width wide along the zero line of Path (default: built-in noise at Scale). Steepness shapes the walls.

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| Position | Vector | the point |
| Path | Number | built-in noise |
| Scale | Number | 300 |
| Width | Number | 32 |
| Depth | Number | 40 |
| Steepness | Number | 0.7 |
| Seed | Number (constant) | 0 |

Outputs: Height (Number), Mask (Number).

### Erosion

#### Thermal Erosion node

Slope-based erosion on a 2D Height: material slides down slopes steeper than Talus degrees, softening cliffs into scree. Works on CellSize-stud tiles.

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| Iterations | Number (constant) | 20 |
| Talus | Number (constant) | 35 |
| Strength | Number (constant) | 0.5 |
| CellSize | Number (constant) | 2 |

Outputs: Height (Number).

#### Hydraulic Erosion node

Rain-driven erosion on a 2D Height: water flows downhill, carving valleys and dropping sediment. Flow is where water gathered (0..1, good for river masks), Deposit where sediment settled.

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| Iterations | Number (constant) | 40 |
| Rain | Number (constant) | 0.02 |
| Erosion | Number (constant) | 0.3 |
| Deposition | Number (constant) | 0.3 |
| Evaporation | Number (constant) | 0.04 |
| Strength | Number (constant) | 1 |
| CellSize | Number (constant) | 2 |

Outputs: Height (Number), Flow (Number), Deposit (Number).

#### Blur Height node

Smooths a 2D Height over Radius studs.

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| Radius | Number (constant) | 8 |
| CellSize | Number (constant) | 2 |

Outputs: Height (Number).

#### Terrace Height node

Cuts Height into terraces Step studs apart, like farmed hillsides.

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| Step | Number | 6 |
| Sharpness | Number | 0.85 |
| Offset | Number | 0 |

Outputs: Height (Number).

#### Beach node

Flattens Height within Width studs of WaterLevel into gentle beaches. Mask is 1 on the beach band (use it for sand).

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| WaterLevel | Number | 0 |
| Width | Number | 4 |
| Flatness | Number | 0.8 |

Outputs: Height (Number), Mask (Number).

#### Displace node

Adds Amplitude × fractal noise to Value (heights or shapes).

| Input | Type | Default |
| --- | --- | --- |
| Value | Number | 0 |
| Position | Vector | the point |
| Amplitude | Number | 6 |
| Scale | Number | 32 |
| Octaves | Number (constant) | 3 |
| Seed | Number (constant) | 0 |

Outputs: Result (Number).

Settings: Dimensions (2D / 3D).

#### Height Clamp node

Keeps Height between Min and Max with Softness studs of rounding.

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| Min | Number | -32 |
| Max | Number | 96 |
| Softness | Number | 4 |

Outputs: Height (Number).

### Masks

#### Height Mask node

1 between Min and Max, fading over Falloff studs. Value defaults to the point's height.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number | the point's height |
| Min | Number | 0 |
| Max | Number | 32 |
| Falloff | Number | 4 |

Outputs: Mask (Number).

#### Slope node

The steepness of Shape (a density) in degrees from flat, its surface Normal, and a Mask that is 1 between MinAngle and MaxAngle.

| Input | Type | Default |
| --- | --- | --- |
| Shape | Number | 0 |
| MinAngle | Number | 0 |
| MaxAngle | Number | 35 |
| Falloff | Number | 5 |

Outputs: Slope (Number), Mask (Number), Normal (Vector).

#### Curvature node

How cupped Value is around the point over Radius studs (wire a 2D Height). Cavity is 1 in hollows and valleys, Peaks on ridges and tops.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number | 0 |
| Radius | Number | 4 |
| Strength | Number | 1 |

Outputs: Curvature (Number), Cavity (Number), Peaks (Number).

#### Depth Below Surface node

How far below the surface of Shape the point is, and a Mask for Min..Max studs deep.

| Input | Type | Default |
| --- | --- | --- |
| Shape | Number | 0 |
| Min | Number | 0 |
| Max | Number | 4 |
| Falloff | Number | 1 |

Outputs: Depth (Number), Mask (Number).

#### Distance To Water node

Height above WaterLevel of a 2D surface Height, and a Mask fading from 1 at the waterline to 0 Range studs above it.

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| WaterLevel | Number | 0 |
| Range | Number | 8 |

Outputs: Distance (Number), Mask (Number).

#### Noise Mask node

Patches of 1 where fractal noise is above Threshold, with Falloff softness. Good for scattering flowers, rocks and biomes.

| Input | Type | Default |
| --- | --- | --- |
| Position | Vector | the point |
| Scale | Number | 48 |
| Threshold | Number | 0 |
| Falloff | Number | 0.15 |
| Octaves | Number (constant) | 3 |
| Seed | Number (constant) | 0 |

Outputs: Mask (Number).

Settings: Dimensions (2D / 3D).

#### Biome Mask node

Weight of Biome from Voronoi Regions outputs, blended across borders within Blend studs.

| Input | Type | Default |
| --- | --- | --- |
| Index | Number | 0 |
| Neighbor | Number | 0 |
| Edge | Number | ∞ |
| Biome | Number | 0 |
| Blend | Number | 24 |

Outputs: Mask (Number).

#### Combine Masks node

Combines masks A and B (Multiply, Min, Max, Add, Subtract, Screen, Difference), clamped to 0..1.

| Input | Type | Default |
| --- | --- | --- |
| A | Number | 1 |
| B | Number | 1 |

Outputs: Mask (Number).

Settings: Mode (Multiply / Min / Max / Add / Subtract / Screen / Difference).

#### Invert Mask node

1 - Mask.

| Input | Type | Default |
| --- | --- | --- |
| Mask | Number | 0 |

Outputs: Mask (Number).

#### Material Mask node

1 where Material is the same material as Match, else 0.

| Input | Type | Default |
| --- | --- | --- |
| Material | Material | none |
| Match | Material | none |

Outputs: Mask (Number).

### Materials

#### Material node

A terrain material. Name a Material instance (searched under the generator, VoxelService, then the game) or leave it empty and use Color, Roughness, Metalness and an optional ColorMap image.

| Input | Type | Default |
| --- | --- | --- |
| Color | Color (constant) | (0.42, 0.4, 0.36) |
| Roughness | Number (constant) | 0.9 |
| Metalness | Number (constant) | 0 |
| Repeat | Number (constant) | 1 |

Outputs: Material (Material).

Settings: Name (text), ColorMap (image asset), CanCollide (on/off, default on).

#### Material Layer node

Layer where Mask is above Threshold, otherwise Base. Blend dithers the border with noise of that many studs.

| Input | Type | Default |
| --- | --- | --- |
| Base | Material | none |
| Layer | Material | none |
| Mask | Number | 0 |
| Threshold | Number | 0.5 |
| Blend | Number | 0 |
| Seed | Number (constant) | 0 |

Outputs: Material (Material).

#### Layer Rules node

VoxelGraph:Layer's rules as a node: Layer where Height is between MinHeight and MaxHeight, the slope of Shape is between MinSlope and MaxSlope and the point is within Depth of the surface (0 = any). Blend jitters the edges.

| Input | Type | Default |
| --- | --- | --- |
| Base | Material | none |
| Layer | Material | none |
| Shape | Number | 0 |
| Height | Number | the point's height |
| MinHeight | Number | -∞ |
| MaxHeight | Number | ∞ |
| MinSlope | Number | 0 |
| MaxSlope | Number | 180 |
| Depth | Number | 0 |
| Blend | Number | 0 |
| Seed | Number (constant) | 0 |

Outputs: Material (Material).

#### Biome Blend node

Picks the material with the largest weight (WeightA..D), dithering transitions over Blend studs so biomes interleave.

| Input | Type | Default |
| --- | --- | --- |
| A | Material | none |
| WeightA | Number | 1 |
| B | Material | none |
| WeightB | Number | 0 |
| C | Material | none |
| WeightC | Number | 0 |
| D | Material | none |
| WeightD | Number | 0 |
| Blend | Number | 4 |
| Seed | Number (constant) | 0 |

Outputs: Material (Material).

#### Material By Noise node

Splits Value (-1..1, e.g. noise) into Count equal bands and picks A, B, C or D; Blend dithers between bands.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number | 0 |
| A | Material | none |
| B | Material | none |
| C | Material | none |
| D | Material | none |
| Blend | Number | 0.1 |
| Seed | Number (constant) | 0 |

Outputs: Material (Material).

Settings: Count (2 / 3 / 4).

#### Select Material node

A when Condition > 0.5, otherwise B.

| Input | Type | Default |
| --- | --- | --- |
| Condition | Number | 1 |
| A | Material | none |
| B | Material | none |

Outputs: Material (Material).

### Water

#### Wave Layer node

One WaveModifier's worth of Gerstner waves: Amplitude studs high, Wavelength studs long, Speed studs/s along Direction, Choppiness 0..1 sharpens crests, Detail 1..8 adds smaller trains, Phase shifts the pattern.

| Input | Type | Default |
| --- | --- | --- |
| Amplitude | Number (constant) | 0.5 |
| Wavelength | Number (constant) | 12 |
| Speed | Number (constant) | 4 |
| Direction | Vector (constant) | (1, 0, 0) |
| Choppiness | Number (constant) | 0.6 |
| Detail | Number (constant) | 8 |
| Phase | Number (constant) | 0 |

Outputs: Waves (Waves).

#### Combine Waves node

Stacks up to four wave layers (16 wave trains in total; Detail counts trains).

| Input | Type | Default |
| --- | --- | --- |
| A | Waves | none |
| B | Waves | none |
| C | Waves | none |
| D | Waves | none |

Outputs: Waves (Waves).

#### Water Look node

How water renders: ShallowColor fades to DeepColor over Clarity studs of depth; Whitecaps, ShoreFoam, Ripples and Scatter scale those effects (1 = default); Reflectance is the Fresnel base; FoamColor tints foam.

| Input | Type | Default |
| --- | --- | --- |
| ShallowColor | Color (constant) | (0.22, 0.62, 0.62) |
| DeepColor | Color (constant) | (0.03, 0.12, 0.2) |
| Clarity | Number (constant) | 10 |
| Whitecaps | Number (constant) | 1 |
| ShoreFoam | Number (constant) | 1 |
| Ripples | Number (constant) | 1 |
| Scatter | Number (constant) | 1 |
| Reflectance | Number (constant) | 0.36 |
| FoamColor | Color (constant) | (0.9, 0.94, 0.96) |

Outputs: Look (Water Look).

#### Ocean node

Sea water up to Level wherever the terrain is lower (and Mask > 0.5). Level also comes out for beaches.

| Input | Type | Default |
| --- | --- | --- |
| Level | Number (constant) | 0 |
| Mask | Number | 1 |
| Color | Color (constant) | (0.06, 0.24, 0.32) |
| Roughness | Number (constant) | 0.05 |
| Waves | Waves | none |
| Look | Water Look | none |

Outputs: Water (Water), Level (Number).

Settings: Material (text).

#### Lake node

Fills basins of a 2D Height with still water up to their rim, never above MaxLevel and only where at least MinDepth deep. Depth and Mask describe the lake bed per column.

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| MaxLevel | Number (constant) | 24 |
| MinDepth | Number (constant) | 0.5 |
| CellSize | Number (constant) | 2 |
| Color | Color (constant) | (0.06, 0.24, 0.32) |
| Roughness | Number (constant) | 0.05 |
| Waves | Waves | none |
| Look | Water Look | none |

Outputs: Water (Water), Depth (Number), Mask (Number).

Settings: Material (text).

#### River node

Carves a river along the zero line of Path (default: built-in noise at Scale) into a 2D Height: Width wide, Depth deep with Bank-wide sloped banks, filled WaterDepth studs. Smoothing levels the water surface; Flow points downstream.

| Input | Type | Default |
| --- | --- | --- |
| Height | Number | 0 |
| Path | Number | built-in noise |
| Scale | Number (constant) | 400 |
| Width | Number (constant) | 12 |
| Depth | Number (constant) | 6 |
| Bank | Number (constant) | 10 |
| WaterDepth | Number (constant) | 4 |
| Smoothing | Number (constant) | 24 |
| Color | Color (constant) | (0.06, 0.24, 0.32) |
| Roughness | Number (constant) | 0.05 |
| Waves | Waves | none |
| Look | Water Look | none |
| Seed | Number (constant) | 0 |

Outputs: Height (Number), Water (Water), Mask (Number), Flow (Vector).

Settings: Material (text).

#### Waterfall node

A falling sheet of water: starts at Top, drops Drop studs, Width wide and Thickness thick, facing Yaw degrees, curving outwards by Curve studs.

| Input | Type | Default |
| --- | --- | --- |
| Top | Vector (constant) | (0, 30, 0) |
| Drop | Number (constant) | 30 |
| Width | Number (constant) | 12 |
| Thickness | Number (constant) | 2 |
| Yaw | Number (constant) | 0 |
| Curve | Number (constant) | 4 |
| Color | Color (constant) | (0.06, 0.24, 0.32) |
| Roughness | Number (constant) | 0.05 |
| Waves | Waves | none |
| Look | Water Look | none |

Outputs: Water (Water).

Settings: Material (text).

#### Water Volume node

Fills any Shape with water (pools, ponds, aquariums).

| Input | Type | Default |
| --- | --- | --- |
| Shape | Number | 1000 |
| Color | Color (constant) | (0.06, 0.24, 0.32) |
| Roughness | Number (constant) | 0.05 |
| Waves | Waves | none |
| Look | Water Look | none |

Outputs: Water (Water).

Settings: Material (text).

#### Combine Water node

Merges two water outputs (the deeper one wins where both are).

| Input | Type | Default |
| --- | --- | --- |
| A | Water | none |
| B | Water | none |

Outputs: Water (Water).

### Grass

#### Grass node

A grass type (all BladeModifier settings). Mask (0..1) is where it grows, HeightScale and Tint vary it per point; everything else is the same for the whole layer.

| Input | Type | Default |
| --- | --- | --- |
| Mask | Number | 1 |
| HeightScale | Number | 1 |
| Tint | Color | (1, 1, 1) |
| Density | Number (constant) | 6 |
| Height | Number (constant) | 1.2 |
| HeightVariation | Number (constant) | 0.4 |
| Width | Number (constant) | 0.09 |
| MaxSlope | Number (constant) | 45 |
| Color | Color (constant) | (0.22, 0.45, 0.12) |
| TipColor | Color (constant) | (0.55, 0.75, 0.3) |
| ColorVariation | Number (constant) | 0.25 |
| Stiffness | Number (constant) | 0.5 |
| LodDistance | Number (constant) | 60 |
| DrawDistance | Number (constant) | 180 |
| Seed | Number (constant) | 1 |

Outputs: Grass (Grass).

Settings: Style (Blade / Flat / Cross), AffectedByWind (on/off, default on), BendAroundParts (on/off, default on), Material (text).

#### Combine Grass node

Groups up to four grass layers into one Grass pin (8 layers per terrain at most).

| Input | Type | Default |
| --- | --- | --- |
| A | Grass | none |
| B | Grass | none |
| C | Grass | none |
| D | Grass | none |

Outputs: Grass (Grass).

