A [MeshPart](MeshPart.md) whose triangles you edit from Luau.

Inherits from MeshPart, so it has `Position`, `CFrame`, `Color`, `Material`, `Anchored`, `CanCollide` and the rest.

- Vertex positions are in studs, relative to the part's `CFrame`.
- `Size` follows the size of the vertices while you edit. Set `Size` yourself to stretch the mesh instead.
- Vertex colors multiply the part's `Color`.
- Normals are smoothed from the faces around each vertex unless you set them.
- Collision: anchored meshes collide with their exact triangles, unanchored ones with their convex hull.
- Edits are gathered and applied once per frame, so adding thousands of vertices in a loop is fast. Rebuilding the collider costs more; turn `CanCollide` off for meshes you change every frame.

Vertices and faces are identified by numbers. Ids stay the same after you remove other vertices or faces.

A triangle's front face is the side where `a`, `b`, `c` go counter-clockwise.

`workspace:Raycast` hits EditableMeshes like any other part.

## Methods

### AddVertex

Adds a vertex and returns its id.

### RemoveVertex

Removes a vertex and every face that uses it.

### AddTriangle

Adds a face from three vertex ids and returns its id.

### RemoveFace

Removes a face.

### RemoveUnused

Removes vertices that no face uses. Returns how many.

### Clear

Removes everything.

### GetVertices

All vertex ids.

### GetFaces

All face ids.

### GetPosition

Vertex position.

### SetPosition

Vertex position.

### GetNormal

Set normal. `nil` means smoothed automatically.

### SetNormal

Set normal. `nil` means smoothed automatically.

### ResetNormals

Makes every normal automatic again.

### GetUV

Texture coordinate, used by the part's `TextureID` and Material maps.

### SetUV

Texture coordinate, used by the part's `TextureID` and Material maps.

### GetColor

Vertex color and alpha.

### SetColor

Vertex color and alpha.

### GetFaceVertices

The three vertex ids of a face.

### SetFaceVertices

The three vertex ids of a face.

### GetAdjacentFaces

Faces that use the vertex.

### GetAdjacentVertices

Vertices that share a face with it.

### FindClosestVertex

The nearest vertex.

### FindVerticesWithinSphere

Vertices inside a sphere.

### FindClosestPointOnSurface

Face id, closest point and barycentric weights.

### RaycastLocal

Face id, hit point and barycentric weights. Uses mesh space, not world space.

### GetSize

Bounds of the vertices.

### GetCenter

Bounds of the vertices.

### ToMesh [yields]

A plain MeshPart with a copy of the geometry. Not parented. Yields while the copy is made on a background thread.

## MeshPart:ToEditable

`MeshPart:ToEditable(): EditableMesh`

Returns a new EditableMesh with a copy of the MeshPart's geometry and properties. It is not parented. It yields while the copy is made, and while the mesh file loads if it isn't loaded yet.

To only read the faces, without making a copy, use [MeshPart:GetTriangles](../world.md#gettriangles): it returns each triangle's corners and normal in world space.

```lua
local editable = workspace.Statue:ToEditable()
for _, vertex in editable:GetVertices() do
	local position = editable:GetPosition(vertex)
	editable:SetPosition(vertex, position + Vector3.new(0, math.sin(position.X) * 0.2, 0))
end
editable.Parent = workspace
workspace.Statue:Destroy()
```

## Example

```lua
local mesh = Instance.new("EditableMesh")
mesh.Anchored = true
local a = mesh:AddVertex(Vector3.new(0, 0, 0))
local b = mesh:AddVertex(Vector3.new(10, 0, 0))
local c = mesh:AddVertex(Vector3.new(0, 0, 10))
mesh:AddTriangle(a, c, b)
mesh:SetColor(b, Color3.new(1, 0, 0))
mesh.Position = Vector3.new(0, 5, 0)
mesh.Parent = workspace
```
