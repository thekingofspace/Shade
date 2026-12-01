# MeshPart

A part drawn with a mesh from an FBX file.

- **Inherits:** [BaseInstance](BaseInstance.md) › [BasePart](BasePart.md) › **MeshPart**
- **Inherited by:** [EditableMesh](EditableMesh.md)
- **Creatable:** `Instance.new("MeshPart")`. Studio's Insert menu lists it under Parts.

The mesh is stretched to fill `Size`. Once the mesh has loaded, physics collides with its exact triangles when anchored and with its convex hull when not, and raycasts test its triangles. `MeshPart:ToEditable()` makes an [EditableMesh](EditableMesh.md) copy. The part isn't drawn until its mesh has loaded. Without a `MeshId` it is drawn as a block.

Also has everything from [BasePart](BasePart.md): the properties, methods and events of BasePart and the classes above it work on MeshPart too. They are listed on those pages and not repeated here. MeshPart adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| MeshId | [AssetRef](../datatypes.md#assetref)`?` (Mesh) | `nil` | The mesh asset. Use `GetAsset("models/Rock.fbx")` for the file, or `GetAsset("models/Props.fbx#Barrel")` for one named mesh inside it. Changing it resets `MeshSize`. |
| TextureId | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | An image drawn with the mesh's own UVs. A [Material](Material.md) or [Texture](Texture.md) color map takes its place. |
| MeshSize | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | The mesh's own size. It is filled in when the mesh first loads; if `Size` is still the default `4, 1, 2` at that moment, `Size` is set to `MeshSize`. *Read only.* |

## Methods

| Method | Description |
| --- | --- |
| [ToEditable](#toeditable)`(): EditableMesh` | *Yields.* Returns a new [EditableMesh](EditableMesh.md) with a copy of the MeshPart's geometry and properties. |
| [GetTriangles](#gettriangles)`(meshSpace: boolean?): { MeshTriangle }` | *Yields.* Returns every triangle of the mesh as a `MeshTriangle`: `{ A: Vector3, B: Vector3, C: Vector3, Normal: Vector3 }`. |

### ToEditable

```lua
MeshPart:ToEditable(): EditableMesh
```

*Yields.*

Returns a new [EditableMesh](EditableMesh.md) with a copy of the MeshPart's geometry and properties. It is not parented. It yields while the copy is made, and while the mesh file loads if it isn't loaded yet. To only read the faces, use `GetTriangles` instead. See [Editable meshes](../editable.md#meshparttoeditable).

```lua
local editable = workspace.Statue:ToEditable()
for _, vertex in editable:GetVertices() do
	local position = editable:GetPosition(vertex)
	editable:SetPosition(vertex, position + Vector3.new(0, math.sin(position.X) * 0.2, 0))
end
editable.Parent = workspace
workspace.Statue:Destroy()
```

### GetTriangles

```lua
MeshPart:GetTriangles(meshSpace: boolean?): { MeshTriangle }
```

*Yields.*

Returns every triangle of the mesh as a `MeshTriangle`: `{ A: Vector3, B: Vector3, C: Vector3, Normal: Vector3 }`. It works on any MeshPart, including an [EditableMesh](EditableMesh.md) (its latest edits included).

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

## Example

```lua
local assets = game:GetService("AssetService")
local rock = Instance.new("MeshPart")
rock.MeshId = assets:GetAsset("models/Rock.fbx")
rock.TextureId = assets:GetAsset("models/RockColor.png")
rock.Anchored = true
rock.Parent = workspace
```

## See also

- [World › MeshPart](../world.md#meshpart)
