# World

These classes make up the 3D world: parts and models, welds, surface looks, highlights, trails, the camera and click detection on parts. Most of them only do something inside [Workspace](services/Workspace.md).

Physics, touch events, animations and the day cycle only run while the game runs (in the player, on Play in Studio). In Studio's edit mode, parts stay where they are.

## BasePart

The abstract base class of every physical part: [Part](#part), [MeshPart](#meshpart) and [Union](#union). Inherits from [BaseInstance](instance.md#baseinstance).

Parts inside [Workspace](services/Workspace.md) are drawn and simulated. Parts in [RenderedStorage](services/RenderedStorage.md) are kept loaded but not shown, with their meshes and textures preloaded. Parts anywhere else, including [GameStorage](services/GameStorage.md), are just data.

A part parented to another part moves with it: changing the parent's `CFrame` moves every descendant part by the same amount. For physics, a part and the parts inside it form one rigid assembly, and an enabled [Weld](#weld) joins two assemblies into one. An assembly with any anchored part doesn't move; the others fall and collide.

Collision groups decide which parts collide. Groups are registered on [PhysicsService](services/PhysicsService.md), at most 32 of them, and `Default` always exists. Studio edits them in the Collision Groups window on the Modelling tab.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CFrame | [CFrame](datatypes.md#cframe) | `CFrame.identity` | Position and rotation of the part's center in world space. Descendant parts move along. |
| Position | [Vector3](datatypes.md#vector3) | `0, 0, 0` | The position part of `CFrame`. Setting it keeps the rotation. Not saved on its own. |
| Orientation | [Vector3](datatypes.md#vector3) | `0, 0, 0` | Rotation in degrees around X, Y and Z, applied in Y, X, Z order. Setting it keeps the position. Not saved on its own. |
| Pivot | [CFrame](datatypes.md#cframe) | `CFrame.identity` | The pivot point relative to the part's `CFrame`. `GetPivot` and `PivotTo` use it. Studio edits it with Pivot editing on the Modelling tab. |
| Size | [Vector3](datatypes.md#vector3) | `4, 1, 2` | Size in studs. Each axis is at least 0.001. |
| Color | [Color3](datatypes.md#color3) | `Color3.fromRGB(163, 162, 165)` | Base color. A [Material](#material) or [Texture](#texture) color multiplies it. |
| Transparency | `number` | `0` | 0 is opaque, 1 is invisible (clamped to 0 to 1). Transparent parts cast lighter shadows. Raycasts skip parts at 1 unless `IncludeTransparent` is set. |
| Material | [Material](#material)`?` | `nil` | The surface look. The Material instance can live anywhere in the tree, and several parts can share one. |
| CastShadow | `boolean` | `true` | Whether the part casts shadows. |
| Anchored | `boolean` | `false` | An anchored part is fixed in place and holds its whole assembly still. |
| Locked | `boolean` | `false` | Locked parts can't be picked or box-selected in Studio's viewport. It has no effect in a running game. |
| CanCollide | `boolean` | `true` | Whether physics pushes other parts out of this one. A part with `false` still detects touches while `CanTouch` is on. With both off the part has no physics collider at all: nothing collides with or touches it, but raycasts and the mouse still find it while `CanQuery` is on, and an unanchored part still adds its mass to its assembly. |
| CanTouch | `boolean` | `true` | Whether this part fires `Touched` and `TouchEnded`. |
| CanQuery | `boolean` | `true` | Whether `Workspace:Raycast`, the mouse's `Hit`/`Target`, InputSinkDetectors and the overlap queries (`GetPartBoundsInBox`, `GetPartBoundsInRadius`, `GetPartsInPart`) can find this part. Studio can still select it. |
| CollisionGroup | `string` | `"Default"` | Name of the part's collision group. Names use letters, digits, spaces, `-` and `_`, up to 50 characters, with no spaces at the ends. An empty string sets `"Default"`. A name that isn't registered acts like `Default`. |
| AssemblyLinearVelocity | [Vector3](datatypes.md#vector3) | `0, 0, 0` | Velocity of the part's assembly in studs per second. Physics writes it to every part of the assembly. Set it to launch or stop the assembly; for an assembly of several parts, set it on the root part (the first anchored part, otherwise the part that comes first in the Workspace tree). Not saved. |
| Force | [Vector3](datatypes.md#vector3) | `0, 0, 0` | A constant world-space force on the part's assembly, applied every physics step. The forces of all parts in an assembly add up. Anchored assemblies ignore it. |

```lua
local part = Instance.new("Part")
part.Size = Vector3.new(4, 1, 4)
part.Position = Vector3.new(0, 10, 0)
part.Color = Color3.fromRGB(255, 120, 0)
part.Parent = workspace

local physics = game:GetService("PhysicsService")
physics:RegisterCollisionGroup("Ghosts")
physics:CollisionGroupSetCollidable("Ghosts", "Default", false)
part.CollisionGroup = "Ghosts"
```

### Methods

#### GetPivot

`GetPivot(): CFrame`

Returns the pivot in world space: `CFrame * Pivot`.

#### PivotTo

`PivotTo(target: CFrame): ()`

Moves the part so its pivot ends up at `target`. Descendant parts move along.

```lua
local door = workspace.Door
door:PivotTo(door:GetPivot() * CFrame.Angles(0, math.rad(90), 0))
```

#### ApplyImpulse

`ApplyImpulse(impulse: Vector3): ()`

Adds a one-time push to the part's assembly. On the next physics step its velocity changes by `impulse` divided by the assembly's mass. Impulses added in the same frame add up. Anchored assemblies ignore it.

```lua
workspace.Crate:ApplyImpulse(Vector3.new(0, 400, 0))
```

#### ApplyAngularImpulse

`ApplyAngularImpulse(impulse: Vector3): ()`

Adds a one-time spin to the part's assembly around its center of mass. The axis is the direction of `impulse`, and the change in spin is `impulse` divided by the assembly's rotational inertia, so bigger and heavier assemblies turn less. Impulses added in the same frame add up. Anchored assemblies ignore it.

```lua
local boat = workspace.Boat
boat:ApplyAngularImpulse(Vector3.new(0, 2000, 0))
```

### Events

#### Touched

`Touched(otherPart: BasePart)`

Fires when another part starts touching this one. It only fires while the game runs, for parts in Workspace, and only on parts whose `CanTouch` is `true`. Parts with `CanCollide` set to `false` still fire it when something passes through them. At least one of the two parts must be unanchored: anchored parts never touch each other, even when a script moves one into another.

```lua
local pad = workspace.JumpPad
pad.Touched:BindAction("launch", function(other)
	if not other.Anchored then
		other.AssemblyLinearVelocity = Vector3.new(0, 80, 0)
	end
end)
```

#### TouchEnded

`TouchEnded(otherPart: BasePart)`

Fires when another part stops touching this one. Same rules as `Touched`.

## Part

The basic building block: a block, ball, cylinder or wedge. Inherits from [BasePart](#basepart).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Shape | [Enum.PartShape](enums.md#partshape) | `Block` | `Block` fills `Size`. `Ball` is a sphere whose diameter is the smallest axis of `Size`. `Cylinder` runs along the X axis: its length is `Size.X` and its diameter the smaller of `Size.Y` and `Size.Z`. `Wedge` is a ramp: full height at the back (+Z) and sloping down to the front (-Z). Collisions and raycasts use the same shape. |

```lua
local ball = Instance.new("Part")
ball.Shape = Enum.PartShape.Ball
ball.Size = Vector3.new(3, 3, 3)
ball.Parent = workspace
```

It adds no methods or events.

## MeshPart

A part drawn with a mesh from an FBX file. Inherits from [BasePart](#basepart). See [FBX models](../models.md#fbx-models) for how meshes are named, sized and imported.

The mesh is stretched to fill `Size`. Once the mesh has loaded, physics collides with its exact triangles when anchored and with its convex hull when not, and raycasts test its triangles. `MeshPart:ToEditable()` makes an [EditableMesh](editable.md#editablemesh) copy. The part isn't drawn until its mesh has loaded. Without a `MeshId` it is drawn as a block.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| MeshId | `AssetRef?` | `nil` | The mesh asset. Use `GetAsset("models/Rock.fbx")` for the file, or `GetAsset("models/Props.fbx#Barrel")` for one named mesh inside it. Changing it resets `MeshSize`. |
| TextureId | `AssetRef?` | `nil` | An image drawn with the mesh's own UVs. A [Material](#material) or [Texture](#texture) color map takes its place. |
| MeshSize | [Vector3](datatypes.md#vector3) | `0, 0, 0` | Read only. The mesh's own size. It is filled in when the mesh first loads; if `Size` is still the default `4, 1, 2` at that moment, `Size` is set to `MeshSize`. |

```lua
local assets = game:GetService("AssetService")
local rock = Instance.new("MeshPart")
rock.MeshId = assets:GetAsset("models/Rock.fbx")
rock.TextureId = assets:GetAsset("models/RockColor.png")
rock.Anchored = true
rock.Parent = workspace
```

### Methods

#### GetTriangles

`GetTriangles(meshSpace: boolean?): { MeshTriangle }`

Returns every triangle of the mesh as a `MeshTriangle`: `{ A: Vector3, B: Vector3, C: Vector3, Normal: Vector3 }`. It works on any MeshPart, including an [EditableMesh](editable.md#editablemesh) (its latest edits included).

- Positions are in world space: the mesh is stretched to `Size` and placed at `CFrame`, exactly as it is drawn and collides.
- `A`, `B`, `C` keep the mesh's winding. `Normal` is the unit face normal of that winding, pointing out of the front side (where `A`, `B`, `C` go counter-clockwise). A triangle with no area has a zero `Normal`.
- Pass `true` for mesh space instead: the mesh's own vertex positions before `Size` and `CFrame`, the space `EditableMesh:GetPosition` and `RaycastLocal` use.
- A MeshPart without a `MeshId` returns an empty table.

It yields while the mesh file loads, if it isn't loaded yet, and while the triangles are gathered on a background thread. It does not change the part: a MeshPart whose `MeshSize` isn't filled in yet and whose `Size` is still the default uses the mesh's own size, the size drawing the part will give it. The table is a copy; it doesn't follow later moves or edits.

```lua
local island = workspace.Island
local up = 0
local centers = {}
for _, triangle in island:GetTriangles() do
	if triangle.Normal.Y > 0.7 then
		up += 1
	end
	table.insert(centers, (triangle.A + triangle.B + triangle.C) / 3)
end
print(`{up} of {#centers} triangles face up`)
```

#### ToEditable

`ToEditable(): EditableMesh`

Returns an editable copy. See [MeshPart:ToEditable](editable.md#meshparttoeditable).

## Union

Several parts combined into one, made with Union on Studio's Modelling tab (Separate undoes it). It can't be created with `Instance.new`. Inherits from [BasePart](#basepart).

The source parts become children of the Union. The Union itself isn't drawn, has no collider and is skipped by raycasts and overlap queries; its child parts are drawn, collide and get hit instead. Moving the Union moves them. Changing its `Size` scales them and their offsets to fit.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| UsePartColor | `boolean` | `false` | When `true`, every part inside is drawn with the Union's `Color` instead of its own. |

It adds no methods or events.

## Model

A container that groups parts so they can be moved, scaled and measured as one. Inherits from [BaseInstance](instance.md#baseinstance).

A model's pivot is its `PrimaryPart`'s pivot when it has one. Otherwise it is the stored `WorldPivot`, and if none was ever set, the center of the parts' bounding box. Animated rigs are models too; see [Animation](animation.md).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| PrimaryPart | [BasePart](#basepart)`?` | `nil` | The model's root part. Its pivot becomes the model's pivot. Animated models need one, and it must be anchored. Only a BasePart can be assigned. |
| Scale | `number` | `1` | The model's current scale. Setting it does the same as `ScaleTo`. |
| WorldPivot | [CFrame](datatypes.md#cframe) | The bounding box center | Reading it returns the model's pivot (the same as `GetPivot`). Setting it stores a pivot, used while `PrimaryPart` is `nil`. |

### Methods

#### GetPivot

`GetPivot(): CFrame`

Returns the model's pivot in world space.

#### PivotTo

`PivotTo(target: CFrame): ()`

Moves every part in the model so the pivot ends up at `target`. Parts keep their offsets from the pivot. Without a `PrimaryPart`, `WorldPivot` is set to `target`.

```lua
local car = workspace.Car
car:PivotTo(car:GetPivot() * CFrame.new(0, 0, -10))
```

#### GetScale

`GetScale(): number`

Returns `Scale`.

#### ScaleTo

`ScaleTo(scale: number): ()`

Sets the model's `Scale`. Part sizes and their distances from the pivot are multiplied by `scale / Scale`, so `ScaleTo(1)` returns the model to the size it had at scale 1. The pivot stays where it is. Raises an error unless `scale` is a positive number.

```lua
car:ScaleTo(2)
print(car:GetScale())
```

#### GetBoundingBox

`GetBoundingBox(): (CFrame, Vector3)`

Returns the box that holds every part in the model, rotated like the pivot: its center as a `CFrame` and its size. A model with no parts returns `CFrame.identity` and `Vector3.zero`.

```lua
local center, size = car:GetBoundingBox()
print("The car is", size.X, "studs wide")
```

#### GetExtentsSize

`GetExtentsSize(): Vector3`

Returns the size from `GetBoundingBox`.

It adds no events.

## Weld

Holds two parts at a fixed offset from each other. Inherits from [BaseInstance](instance.md#baseinstance).

Only welds inside [Workspace](services/Workspace.md) take effect. The weld keeps `Part1` at `Part0.CFrame * C0 * C1:Inverse()`. Setting `Part0` or `Part1` captures the current offset: once both are set, `C0` becomes `Part0.CFrame:Inverse() * Part1.CFrame` and `C1` becomes `CFrame.identity`, so the parts stay where they are.

In edit mode Studio solves welds directly, which is how welded parts follow animated rigs. During play, welds in an assembly with an anchored part are solved the same way, and welds between unanchored parts join them into one physics body.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Part0 | [BasePart](#basepart)`?` | `nil` | The part that leads. |
| Part1 | [BasePart](#basepart)`?` | `nil` | The part that follows. A weld whose two parts are the same part does nothing. |
| C0 | [CFrame](datatypes.md#cframe) | `CFrame.identity` | Offset from `Part0`. |
| C1 | [CFrame](datatypes.md#cframe) | `CFrame.identity` | Offset from `Part1`. |
| Enabled | `boolean` | `true` | A disabled weld is ignored. |

```lua
local weld = Instance.new("Weld")
weld.Part0 = workspace.Cart
weld.Part1 = workspace.Crate
weld.Parent = workspace.Cart
```

It adds no methods or events.

## Material

A reusable surface look: color, roughness, metalness, glow, glass, texture maps or a custom shader. Parts use it through their `Material` property. Inherits from [BaseInstance](instance.md#baseinstance).

Changing a Material changes every part that uses it. By default texture maps tile in a box projection at 4 studs per tile; `Repeat` scales the tiling and `Mapping` picks the projection. A [Texture](#texture) on a part replaces the Material's maps on that part.

`Emissive` × `EmissiveStrength` is added after the camera exposure, so glowing surfaces look the same by day and night and under both lighting technologies. Strength 1 is about a white surface in daylight; values up to about 10 are used as is and larger ones are compressed (100 gives about 71, 1000 the maximum of 200), so the whole range stays usable. `Glow` adds a halo that doesn't depend on bloom. `Transmission` turns the Material into glass that refracts what is behind it; keep the part's `Transparency` at 0 for glass, because Transparency fades the whole part, refraction included. See the [Material class page](classes/Material.md) for details.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Color | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Combines with the part's `Color` as `ColorMode` says. |
| ColorMode | [Enum.MaterialColorMode](enums.md#materialcolormode) | `Multiply` | `Multiply` multiplies the part's `Color` by `Color`; `Replace` ignores the part's colour and uses `Color` × `ColorMap` alone. |
| Roughness | `number` | `0.5` | 0 is mirror smooth, 1 is fully rough (0 to 1). |
| Metalness | `number` | `0` | 0 is non-metal, 1 is metal (0 to 1). |
| Emissive | [Color3](datatypes.md#color3) | `Color3.new(0, 0, 0)` | Colour of the light the surface gives off. |
| EmissiveStrength | `number` | `0` | Brightness of `Emissive` (0 to 1000); up to about 10 it is display brightness, above that it is compressed. |
| Glow | `number` | `0` | Soft halo around opaque parts (0 to 10), independent of bloom. Without emissive light it also lights the surface in the part's own colour, like Neon. |
| Transmission | `number` | `0` | How much light passes through and refracts what is behind (0 to 1). |
| IOR | `number` | `1.5` | Index of refraction (1 to 3). Water 1.33, glass 1.5. |
| Thickness | `number` | `0.5` | Depth of the material in studs (0 to 100); larger values shift the background further. |
| AttenuationColor | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Colour light turns after `AttenuationDistance` studs inside. |
| AttenuationDistance | `number` | `0` | Distance for `AttenuationColor` in studs (0 to 10000); 0 turns tinting off. |
| ColorMap | `AssetRef?` | `nil` | Image for the base color. |
| NormalMap | `AssetRef?` | `nil` | Normal map image. |
| RoughnessMap | `AssetRef?` | `nil` | Roughness image. |
| MetalnessMap | `AssetRef?` | `nil` | Metalness image. |
| HeightMap | `AssetRef?` | `nil` | Height image for parallax depth. |
| HeightScale | `number` | `0.05` | Depth of the height map (0 to 1). |
| Mapping | [Enum.TextureMapping](enums.md#texturemapping) | `Tiled` | `Tiled` box-projects the maps, `Mesh` uses the mesh's UVs, `Triplanar` blends three projections so curved parts have no seams. |
| Repeat | `number` | `1` | Tiling scale for the maps (0.01 to 1000). One tile spans 4 / Repeat studs. |
| Pattern | [Enum.MaterialPattern](enums.md#materialpattern) | `Regular` | `Organic` breaks up visible tiling on large surfaces with randomly placed, rotated and blended patches (three samples per map, nine with `Triplanar`). |
| RandomOffset | `boolean` | `true` | Each part starts its maps at its own random spot, stable across moves and loads. Turn off when maps must line up across parts. |
| RandomRotation | `boolean` | `false` | Also turns each part's maps by a random multiple of 90°. For non-directional textures such as rock or grass. |
| OcclusionMap | `AssetRef?` | `nil` | Ambient occlusion image. |
| EmissiveMap | `AssetRef?` | `nil` | Glow image. |
| Shader | `AssetRef?` | `nil` | A shader asset (`.shad` graph or `.shadcode` code). When set, parts using this Material are drawn with the shader instead of the standard surface; the shader's input already includes this Material's values and maps (see [Shaders](../shaders.md#material-maps)). |

```lua
local assets = game:GetService("AssetService")
local metal = Instance.new("Material")
metal.Name = "BrushedMetal"
metal.Metalness = 0.9
metal.Roughness = 0.35
metal.ColorMap = assets:GetAsset("textures/metal.png")
metal.Parent = workspace

workspace.Crate.Material = metal
```

### Methods

Shader parameters are named values passed to the Material's `Shader`. Studio lists them in the Properties panel under **Shader Parameters**, and their values are saved with the scene (see [Shaders](../shaders.md#editing-in-studio)). Graph shaders read them with the `Parameter` node; code shaders with `parameter("Name")`. Each shader gets up to 16 parameters, and a Material stores up to 64 names.

#### SetParameter

`SetParameter(name: string, value: number | boolean | Vector2 | Vector3 | Color3): ()`

Sets a shader parameter. Any other value type raises an error.

```lua
local lava = workspace.LavaMaterial
lava:SetParameter("FlowSpeed", 2.5)
lava:SetParameter("Tint", Color3.fromRGB(255, 80, 0))
```

#### GetParameter

`GetParameter(name: string): (number | boolean | Vector2 | Vector3 | Color3)?`

Returns the value set with `SetParameter`, or `nil` if it wasn't set.

#### ClearParameter

`ClearParameter(name: string): ()`

Removes a parameter. The shader goes back to the parameter's default.

#### SetTexture

`SetTexture(name: string, image: (AssetRef | EditableImage)?): ()`

Sets one of the shader's image parameters. The shader declares it with `@texture("Name")` in code, with or without a default image, or with the Texture node's `Name` field in a graph (see [Image parameters](../shaders.md#image-parameters)). `image` is an image `AssetRef` from `AssetService:GetAsset` or an [EditableImage](editable.md#editableimage); `nil` goes back to the shader's default. A path string, a non-image asset or an empty name raises an error. A shader has up to 4 image slots, and a Material stores up to 64 image names.

```lua
local assets = game:GetService("AssetService")
workspace.LavaMaterial:SetTexture("Flow", assets:GetAsset("textures/lava_flow.png"))
```

#### GetTexture

`GetTexture(name: string): AssetRef?`

Returns the image set with `SetTexture` as an `AssetRef`, or `nil`. The shader's own default isn't returned.

#### ClearTexture

`ClearTexture(name: string): ()`

Removes the image set with `SetTexture`, so the shader uses its default again. A slot with no default samples white.

It adds no events.

## Texture

Overrides a part's surface maps. Put it inside a [BasePart](#basepart). Inherits from [BaseInstance](instance.md#baseinstance).

When a part has a Texture, its maps replace the maps of the part's [Material](#material). The Material's roughness, metalness and glow still apply. The first Texture child is used.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Color | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Multiplies the part's `Color`. |
| Mapping | [Enum.TextureMapping](enums.md#texturemapping) | `Tiled` | `Tiled` box-projects the maps at 4 studs per tile. `Mesh` uses the mesh's own UVs. `Triplanar` blends three projections so curved parts and wedge slopes have no seams. |
| Repeat | `number` | `1` | Tiling scale (0.01 to 1000). |
| Pattern | [Enum.MaterialPattern](enums.md#materialpattern) | `Regular` | Same as [Material](#material)`.Pattern`, for this Texture's maps. |
| RandomOffset | `boolean` | `true` | Same as [Material](#material)`.RandomOffset`. |
| RandomRotation | `boolean` | `false` | Same as [Material](#material)`.RandomRotation`. |
| ColorMap | `AssetRef?` | `nil` | Image for the base color. |
| NormalMap | `AssetRef?` | `nil` | Normal map image. |
| RoughnessMap | `AssetRef?` | `nil` | Roughness image. |
| MetalnessMap | `AssetRef?` | `nil` | Metalness image. |
| EmissiveMap | `AssetRef?` | `nil` | Glow image. |
| OcclusionMap | `AssetRef?` | `nil` | Ambient occlusion image. |
| HeightMap | `AssetRef?` | `nil` | Height image for parallax depth. |
| HeightScale | `number` | `0.05` | Depth of the height map (0 to 1). |

```lua
local texture = Instance.new("Texture")
texture.ColorMap = game:GetService("AssetService"):GetAsset("textures/brick.png")
texture.Repeat = 2
texture.Parent = workspace.Wall
```

It adds no methods or events.

## Shadable

Draws a shader on top of a part or a GUI object, without replacing its own look. Put it inside a [BasePart](#basepart) or a [GuiObject](gui-objects.md#guiobject). Inside a [BladeModifier](voxels.md#custom-blade-shaders) it draws the blades themselves instead. Inherits from [BaseInstance](instance.md#baseinstance).

On a part, the shader is drawn as a blended layer on the part's mesh, grown outward by `Inflate` studs on each side. It casts no shadow. On a GUI object, it covers the object's rectangle and follows its [UICorner](gui-modifiers.md#uicorner) radius; `Inflate` isn't used there. A Shadable without a `Shader` draws nothing. A part or GUI object can have several.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Shader | `AssetRef?` | `nil` | The shader asset (`.shad` graph or `.shadcode` code). |
| Enabled | `boolean` | `true` | Hides the layer when `false`. |
| Color | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Color passed to the shader. |
| Transparency | `number` | `0` | Transparency of the layer (0 to 1). At 1 it is hidden. |
| Inflate | `number` | `0.01` | How far the layer sits outside the part's surface, in studs (0 to 10). Parts only. |

### Methods

Shader parameters work the same way as on [Material](#material): the shader reads them by name, up to 16 per shader.

#### SetParameter

`SetParameter(name: string, value: number | boolean | Vector2 | Vector3 | Color3): ()`

Sets a shader parameter.

```lua
local glow = Instance.new("Shadable")
glow.Shader = game:GetService("AssetService"):GetAsset("shaders/Pulse.shad")
glow.Inflate = 0.05
glow.Parent = workspace.Orb
glow:SetParameter("Speed", 2)
```

#### GetParameter

`GetParameter(name: string): (number | boolean | Vector2 | Vector3 | Color3)?`

Returns the value set with `SetParameter`, or `nil`.

#### ClearParameter

`ClearParameter(name: string): ()`

Removes a parameter, so the shader uses its default.

#### SetTexture

`SetTexture(name: string, image: (AssetRef | EditableImage)?): ()`

Sets one of the shader's image parameters, the same as on [Material](#material). It works for a Shadable on a part, on a GUI object and inside a BladeModifier. A shader can declare a slot without a default image, so each Shadable supplies its own:

```wgsl
@texture("Pattern")

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let image = texture("Pattern", input.uv);
    out.color = image.rgb * input.color;
    out.alpha = select(0.0, image.a * input.alpha, has_texture("Pattern"));
    return out;
}
```

```lua
local assets = game:GetService("AssetService")
workspace.Orb.Shadable:SetTexture("Pattern", assets:GetAsset("textures/lava_flow.png"))
```

#### GetTexture

`GetTexture(name: string): AssetRef?`

Returns the image set with `SetTexture`, or `nil`.

#### ClearTexture

`ClearTexture(name: string): ()`

Removes the image set with `SetTexture`, so the shader uses its default again.

It adds no events.

## EffectMedium

A box of space filled by a shader. Use it for smoke, fog banks, fire, magic and other volume effects. Inherits from [BaseInstance](instance.md#baseinstance).

Put it in Workspace, at any depth. The shader must be a `.shadcode` file with a `medium` function (see [Shaders](../shaders.md#effect-mediums)). The engine marches a ray through the box for each pixel and asks the shader for a color and a density at each step. Denser samples block more of what is behind. Scene geometry inside the box cuts the effect off at the right depth. It casts no shadows and isn't picked by raycasts or clicks.

Inside a [BasePart](#basepart), a [Model](#model), a [Bone](animation.md#bone) or another EffectMedium, its `CFrame` is an offset from that parent, so it moves and turns with it. Anywhere else, `CFrame` is in world space.

```lua
local trail = Instance.new("EffectMedium")
trail.Shader = game:GetService("AssetService"):GetAsset("shaders/Smoke.shadcode")
trail.Size = Vector3.new(3, 3, 6)
trail.CFrame = CFrame.new(0, 0, 4)
trail.Parent = workspace.Rocket
```

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CFrame | [CFrame](datatypes.md#cframe) | `CFrame.new()` | Center and rotation of the box. An offset from the parent when the parent is a part, model, bone or EffectMedium. |
| Position | [Vector3](datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | Center of the box. Not saved; it is part of `CFrame`. |
| Size | [Vector3](datatypes.md#vector3) | `Vector3.new(8, 8, 8)` | Size of the box in studs. |
| Shader | `AssetRef?` | `nil` | A `.shadcode` shader with `fn medium`. Without one, nothing is drawn. |
| Enabled | `boolean` | `true` | Hides the effect when `false`. |
| Color | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Passed to the shader as `input.color`. |
| Transparency | `number` | `0` | Fades the whole effect (0 to 1). At 1 it is hidden. |
| Density | `number` | `1` | Multiplies the density the shader returns (0 to 1000). |
| Steps | `number` | `48` | Samples per pixel (1 to 256). More steps look smoother and cost more. |

```lua
local smoke = Instance.new("EffectMedium")
smoke.Shader = game:GetService("AssetService"):GetAsset("shaders/Smoke.shadcode")
smoke.Size = Vector3.new(12, 16, 12)
smoke.Position = Vector3.new(0, 8, 0)
smoke.Color = Color3.fromRGB(200, 200, 210)
smoke.Parent = workspace
smoke:SetParameter("Speed", 0.8)
```

### Methods

Studio's Properties panel lists the shader's parameters and named textures under **Shader Parameters** (see [Shaders](../shaders.md#editing-in-studio)).

EffectMedium has the same shader methods as [Material](#material): `SetParameter`, `GetParameter`, `ClearParameter`, `SetTexture`, `GetTexture` and `ClearTexture`. `SetTexture` fills the shader's image parameters (`@texture("Name")`, with or without a default) with an image `AssetRef` or an EditableImage; see [Image parameters](../shaders.md#image-parameters).

```lua
local fire = workspace.Campfire.Flames
fire:SetTexture("Flipbook", game:GetService("AssetService"):GetAsset("textures/fire_sheet.png"))
fire:SetParameter("Frame", 0)
game:GetService("RunService").Heartbeat:BindAction("flipbook", function()
    fire:SetParameter("Frame", math.floor(os.clock() * 24) % 16)
end)
```

It adds no events.

## PhysicsObject

Tunes how a part moves in physics. Put it inside a [BasePart](#basepart). Inherits from [BaseInstance](instance.md#baseinstance).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Turns the settings off. |
| Mass | `number` | `0` | Mass of the part. 0 uses its volume. |
| Weight | `number` | `1` | Gravity multiplier for the part's assembly. 0 floats, 2 falls twice as fast. |
| Bounciness | `number` | `0.3` | 0 to 1. How much speed is kept when it hits something. |
| Friction | `number` | `0.5` | 0 to 2. How much it grips surfaces. |
| Drag | `number` | `0.05` | Air resistance. Slows movement and spinning. |
| WindInfluence | `number` | `1` | How strongly [Workspace.Wind](services/Workspace.md#properties) pushes the part. 0 ignores wind. |
| Buoyancy | `number` | `1.5` | How strongly water pushes the part up, compared with its weight when fully under water. Above 1 floats, 1 hovers in place, below 1 sinks. 0 ignores water. |
| InWater | `boolean` | `false` | Read only. `true` while part of the part is under voxel water. |

Wind pushes in proportion to the part's size and to how much faster the wind is than the part. Friction holds heavy parts in place until the wind is strong enough.

### Floating

Parts with a PhysicsObject float in voxel water, which is any chunk drawn with a [WaveModifier](voxels.md#wavemodifier). Water pushes up on each corner of the part separately, following the moving waves, so parts bob, tilt and roll with them. Water also drags on the part, so it settles instead of bouncing forever. A part rides at the depth where its `Buoyancy` balances its assembly's weight: with `Buoyancy` 2 and no other weight, a box floats half under water. Parts welded to a floating part add weight but don't float themselves unless they have their own PhysicsObject.

A part that drops into water fast fires [VoxelService.Splash](services/VoxelService.md#splash), and every floating part leaves foam and a wake on the water. See [Water](voxels.md#water).

```lua
local raft = Instance.new("Part")
raft.Size = Vector3.new(6, 1, 6)
raft.Position = Vector3.new(0, 10, 0)
raft.Parent = workspace
local physics = Instance.new("PhysicsObject")
physics.Buoyancy = 2.5
physics.Parent = raft
```

```lua
local leaf = Instance.new("Part")
leaf.Size = Vector3.new(1, 0.1, 1)
leaf.Position = Vector3.new(0, 10, 0)
leaf.Parent = workspace
local physics = Instance.new("PhysicsObject")
physics.Weight = 0.2
physics.Drag = 2
physics.WindInfluence = 4
physics.Parent = leaf
workspace.Wind = Vector3.new(40, 0, 0)
```

## Highlight

Draws a colored fill and an outline over a part or every part in a model. Inherits from [BaseInstance](instance.md#baseinstance).

Only Highlights inside [Workspace](services/Workspace.md) are drawn. The target is `Adornee`, or the Highlight's parent when `Adornee` is `nil`. Every [BasePart](#basepart) in the target is highlighted, the target itself included.

The whole target is treated as one shape. The fill is a flat, unlit color over its silhouette, so overlapping parts don't stack. The outline is a thin line of constant screen width around the outer edge of that silhouette, with no lines between the parts inside it. Up to 31 Highlights draw at once; extra ones are skipped. Where two highlighted objects overlap, the closer one wins.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Adornee | [BaseInstance](instance.md#baseinstance)`?` | `nil` | The instance to highlight. `nil` means the parent. |
| Enabled | `boolean` | `true` | Hides the highlight when `false`. |
| FillColor | [Color3](datatypes.md#color3) | `Color3.new(1, 0, 0)` | Fill color. |
| FillTransparency | `number` | `0.5` | Fill transparency (0 to 1). |
| OutlineColor | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Outline color. |
| OutlineTransparency | `number` | `0` | Outline transparency (0 to 1). |
| DepthMode | [Enum.HighlightDepthMode](enums.md#highlightdepthmode) | `AlwaysOnTop` | `AlwaysOnTop` shows the highlight through other parts. `Occluded` hides it behind them. |

```lua
local highlight = Instance.new("Highlight")
highlight.FillColor = Color3.fromRGB(255, 220, 0)
highlight.DepthMode = Enum.HighlightDepthMode.Occluded
highlight.Parent = workspace.Treasure
```

It adds no methods or events.

## Trail

A ribbon left behind a moving part. Inherits from [BaseInstance](instance.md#baseinstance). Full reference: [Trail](classes/Trail.md).

Put it inside a [BasePart](#basepart) or a [Bone](animation.md#bone) in [Workspace](services/Workspace.md). A Trail has two points, `Point0` and `Point1`, in its parent's space. While enabled it lays down a segment each time either point has moved `MinLength` studs; segments fade out after `Lifetime` seconds. `Color`, `Transparency` and `WidthScale` are read along each segment's age (0 newest, 1 oldest). It follows the part through scripts, physics and animations, and in Studio's edit mode too. It is drawn on the client only: no collisions, raycasts or clicks.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Point0 | [Vector3](datatypes.md#vector3) | `Vector3.new(0, 0.5, 0)` | First edge, in the parent's space. |
| Point1 | [Vector3](datatypes.md#vector3) | `Vector3.new(0, -0.5, 0)` | Second edge, in the parent's space. |
| Enabled | `boolean` | `true` | Stops new segments when `false`; existing ones fade out. |
| Lifetime | `number` | `2` | Seconds each segment lasts (0.01 to 20). |
| MinLength | `number` | `0.1` | Studs either point must move before a new segment. |
| MaxLength | `number` | `0` | Longest ribbon in studs; 0 means no limit. |
| WidthScale | [NumberSequence](datatypes.md#numbersequence) | `NumberSequence.new(1)` | Width along the age, times the distance between the points. |
| Color | [ColorSequence](datatypes.md#colorsequence) | `ColorSequence.new(Color3.new(1, 1, 1))` | Color along the age. |
| Transparency | [NumberSequence](datatypes.md#numbersequence) | `NumberSequence.new(0.5)` | Transparency along the age. |
| FaceCamera | `boolean` | `false` | Turns the ribbon toward the camera. |
| LightEmission | `number` | `0` | 0 blends normally, 1 adds light. |
| LightInfluence | `number` | `0` | How much scene lighting affects the ribbon. |
| Brightness | `number` | `1` | Multiplies the ribbon's own light. |
| Texture | `string` | `""` | Image drawn along the ribbon. |
| TextureLength | `number` | `1` | Repeat length, see `TextureMode`. |
| TextureMode | [Enum.TextureMode](enums.md#texturemode) | `Stretch` | How the texture is laid along the ribbon. |

`trail:Clear()` removes every segment at once.

```lua
local trail = Instance.new("Trail")
trail.Point0 = Vector3.new(0, 2, 0)
trail.Point1 = Vector3.new(0, -2, 0)
trail.Color = ColorSequence.new(Color3.fromRGB(255, 200, 80), Color3.fromRGB(255, 60, 30))
trail.Transparency = NumberSequence.new(0, 1)
trail.LightEmission = 1
trail.Parent = workspace.Sword
```

## Camera

A point of view. The camera in [Workspace](services/Workspace.md)'s `CurrentCamera` is the one that renders the game. Inherits from [BaseInstance](instance.md#baseinstance).

With `CameraType` set to `Freecam`, the current camera flies with the mouse and keyboard: hold the right mouse button to look around, move with W, A, S and D, go up and down with E and Q, hold Shift to go faster, and scroll to move forward or back (Shift with the wheel changes the speed). With `Scriptable`, only scripts move it.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CameraType | [Enum.CameraType](enums.md#cameratype) | `Freecam` | `Freecam` or `Scriptable`. |
| CFrame | [CFrame](datatypes.md#cframe) | `CFrame.lookAt(Vector3.new(0, 8, 16), Vector3.zero)` | Position and rotation. The camera looks along `CFrame.LookVector`. |
| Position | [Vector3](datatypes.md#vector3) | `0, 8, 16` | The position part of `CFrame`. Setting it keeps the rotation. Not saved on its own. |
| FieldOfView | `number` | `70` | Vertical field of view in degrees (1 to 120). |
| ViewportSize | [Vector2](datatypes.md#vector2) | The viewport size | Read only. Size of the game view in pixels. `GetPropertyChangedSignal("ViewportSize")` fires when it changes. |

```lua
local camera = workspace.CurrentCamera
camera.CameraType = Enum.CameraType.Scriptable
camera.CFrame = CFrame.lookAt(Vector3.new(0, 20, 30), Vector3.zero)
camera.FieldOfView = 50
```

### Methods

Viewport coordinates are pixels from the top-left corner of the game view.

#### ViewportPointToRay

`ViewportPointToRay(x: number, y: number, depth: number?): Ray`

Returns a ray from the camera through the pixel at `x`, `y`. Its direction is a unit vector. `depth` moves the origin that many studs along the ray (default 0).

```lua
local size = camera.ViewportSize
local ray = camera:ViewportPointToRay(size.X / 2, size.Y / 2)
local result = workspace:Raycast(ray.Origin, ray.Direction * 500)
if result then
	print("Looking at", result.Instance.Name)
end
```

#### ScreenPointToRay

`ScreenPointToRay(x: number, y: number, depth: number?): Ray`

The same as `ViewportPointToRay`.

#### WorldToViewportPoint

`WorldToViewportPoint(point: Vector3): (Vector3, boolean)`

Projects a world point into the viewport. Returns a Vector3 whose `X` and `Y` are the pixel position and whose `Z` is the distance in front of the camera, plus `true` when the point is in front of the camera and inside the view.

```lua
local screen, visible = camera:WorldToViewportPoint(workspace.Flag.Position)
if visible then
	print("Flag at pixel", screen.X, screen.Y)
end
```

#### WorldToScreenPoint

`WorldToScreenPoint(point: Vector3): (Vector3, boolean)`

The same as `WorldToViewportPoint`.

#### GetScreenBounds

`GetScreenBounds(target: Instance): (Rect?, boolean)`

Returns the rectangle a part or model covers on screen, in viewport pixels, plus `true` when any of it is inside the view. The target can be a BasePart (including a MeshPart from an FBX file), a Model or any instance: the bounds cover every BasePart in it, using each part's box (`CFrame` and `Size`). Parts of the box behind the camera are cut off at the camera, so a model you are standing inside still gets sensible bounds. The rectangle isn't clipped to the view, so it can reach past the edges. Returns `nil, false` when the whole target is behind the camera or it has no parts. Walls in front of the target don't count; cast a ray if you need to know whether it is hidden.

```lua
local bounds, onScreen = camera:GetScreenBounds(workspace.Dragon)
if onScreen then
	marker.Position = UDim2.fromOffset(bounds.Min.X, bounds.Min.Y)
	marker.Size = UDim2.fromOffset(bounds.Width, bounds.Height)
end
```

#### IsOnScreen

`IsOnScreen(target: Instance): boolean`

Returns `true` when any part of the target's box is inside the view and in front of the camera. It's the second value of `GetScreenBounds`.

```lua
RunService.Heartbeat:Connect(function()
	arrow.Visible = not camera:IsOnScreen(workspace.Objective)
end)
```

It adds no events.

## InputSinkDetector

Detects mouse hovers, clicks and drags on parts. Put it inside a [BasePart](#basepart) or a [Model](#model). Inherits from [BaseInstance](instance.md#baseinstance).

Each frame the engine casts a ray from the current camera through the mouse. When it hits a part, the detector is the first InputSinkDetector found in that part or in one of its ancestors, so a detector in a model covers all of its parts. The hit counts only within `MaxActivationDistance`. GUI under the mouse blocks detection, and fully transparent parts are skipped.

Mouse buttons 1, 2 and 3 fire `InputBegan` and `InputEnded`. Holding the left button and moving the mouse drags: the drag happens on a plane that faces the camera through the point where the part was grabbed.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | A disabled detector ignores the mouse. |
| MaxActivationDistance | `number` | `32` | Largest distance in studs from the camera to the hit point (0 to 1000000). |
| SinkInput | `boolean` | `true` | When `true`, clicks on the detector are not passed on to [UserInputService](services/UserInputService.md) and other listeners. |
| HoverCursor | [Enum.CursorType](enums.md#cursortype) | `Default` | The mouse cursor while the mouse is over the detector or drags it, such as `Pointer` or `Grab`. `Default` leaves the cursor alone. A hovered UISink's `HoverCursor` wins over it, and it wins over `UserInputService.MouseCursor` and `MouseIcon`. See [Mouse cursor](services/UserInputService.md#mouse-cursor). |
| Hovered | `boolean` | `false` | Read only. Whether the mouse is over the detector. |
| Dragging | `boolean` | `false` | Read only. Whether a drag is in progress. |

```lua
local button = workspace.Button
local detector = Instance.new("InputSinkDetector")
detector.MaxActivationDistance = 20
detector.Parent = button

detector.InputBegan:BindAction("press", function(input)
	if input.UserInputType == Enum.UserInputType.MouseButton1 then
		button.Color = Color3.fromRGB(0, 200, 0)
	end
end)
```

### Events

#### InputBegan

`InputBegan(input: InputObject)`

Fires when a mouse button is pressed while the detector is hovered.

#### InputEnded

`InputEnded(input: InputObject)`

Fires when a button that was pressed on the detector is released, even if the mouse has moved off it.

#### MouseHoverEnter

`MouseHoverEnter()`

Fires when the mouse moves onto the detector's parts.

#### MouseHoverLeave

`MouseHoverLeave()`

Fires when the mouse moves off them.

#### DragBegan

`DragBegan(grabPoint: Vector3)`

Fires on the first mouse move after the left button was pressed on the detector. `grabPoint` is the world position that was clicked.

#### Dragged

`Dragged(offset: Vector3)`

Fires on every mouse move during a drag. `offset` goes from the grab point to the point under the mouse, in world space.

```lua
local start
detector.DragBegan:BindAction("grab", function()
	start = button.Position
end)
detector.Dragged:BindAction("move", function(offset)
	button.Position = start + offset
end)
```

#### DragEnded

`DragEnded(offset: Vector3)`

Fires when the left button is released after a drag, with the last offset.
