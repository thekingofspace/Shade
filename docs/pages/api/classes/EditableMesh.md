# EditableMesh

A [MeshPart](MeshPart.md) whose triangles you edit from Luau.

- **Inherits:** [BaseInstance](BaseInstance.md) › [BasePart](BasePart.md) › [MeshPart](MeshPart.md) › **EditableMesh**
- **Creatable:** `Instance.new("EditableMesh")`. Studio's Insert menu lists it under Parts.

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

Also has everything from [MeshPart](MeshPart.md): the properties, methods and events of MeshPart and the classes above it work on EditableMesh too. They are listed on those pages and not repeated here. EditableMesh adds no properties or events of its own.

## Methods

| Method | Description |
| --- | --- |
| [AddVertex](#addvertex)`(position: Vector3): number` | Adds a vertex and returns its id. |
| [RemoveVertex](#removevertex)`(vertex: number): boolean` | Removes a vertex and every face that uses it. |
| [AddTriangle](#addtriangle)`(a: number, b: number, c: number): number` | Adds a face from three vertex ids and returns its id. |
| [RemoveFace](#removeface)`(face: number): boolean` | Removes a face. |
| [RemoveUnused](#removeunused)`(): number` | Removes vertices that no face uses. |
| [Clear](#clear)`(): ()` | Removes everything. |
| [ResetNormals](#resetnormals)`(): ()` | Makes every normal automatic again. |
| [GetVertices](#getvertices)`(): { number }` | All vertex ids. |
| [GetFaces](#getfaces)`(): { number }` | All face ids. |
| [GetPosition](#getposition)`(vertex: number): Vector3` | Vertex position. |
| [SetPosition](#setposition)`(vertex: number, position: Vector3): ()` | Vertex position. |
| [GetNormal](#getnormal)`(vertex: number): Vector3?` | Set normal. |
| [SetNormal](#setnormal)`(vertex: number, normal: Vector3?): ()` | Set normal. |
| [GetUV](#getuv)`(vertex: number): Vector2` | Texture coordinate, used by the part's `TextureID` and Material maps. |
| [SetUV](#setuv)`(vertex: number, uv: Vector2): ()` | Texture coordinate, used by the part's `TextureID` and Material maps. |
| [GetColor](#getcolor)`(vertex: number): (Color3, number)` | Vertex color and alpha. |
| [SetColor](#setcolor)`(vertex: number, color: Color3, alpha: number?): ()` | Vertex color and alpha. |
| [GetFaceVertices](#getfacevertices)`(face: number): { number }` | The three vertex ids of a face. |
| [SetFaceVertices](#setfacevertices)`(face: number, vertices: { number }): ()` | The three vertex ids of a face. |
| [GetAdjacentFaces](#getadjacentfaces)`(vertex: number): { number }` | Faces that use the vertex. |
| [GetAdjacentVertices](#getadjacentvertices)`(vertex: number): { number }` | Vertices that share a face with it. |
| [FindClosestVertex](#findclosestvertex)`(point: Vector3): number?` | The nearest vertex. |
| [FindVerticesWithinSphere](#findverticeswithinsphere)`(center: Vector3, radius: number): { number }` | Vertices inside a sphere. |
| [FindClosestPointOnSurface](#findclosestpointonsurface)`(point: Vector3): (number?, Vector3?, Vector3?)` | Face id, closest point and barycentric weights. |
| [RaycastLocal](#raycastlocal)`(origin: Vector3, direction: Vector3): (number?, Vector3?, Vector3?)` | Face id, hit point and barycentric weights. |
| [GetSize](#getsize)`(): Vector3` | Bounds of the vertices. |
| [GetCenter](#getcenter)`(): Vector3` | Bounds of the vertices. |
| [ToMesh](#tomesh)`(): MeshPart` | *Yields.* A plain MeshPart with a copy of the geometry. |

### AddVertex

```lua
EditableMesh:AddVertex(position: Vector3): number
```

Adds a vertex and returns its id.

### RemoveVertex

```lua
EditableMesh:RemoveVertex(vertex: number): boolean
```

Removes a vertex and every face that uses it.

### AddTriangle

```lua
EditableMesh:AddTriangle(a: number, b: number, c: number): number
```

Adds a face from three vertex ids and returns its id.

### RemoveFace

```lua
EditableMesh:RemoveFace(face: number): boolean
```

Removes a face.

### RemoveUnused

```lua
EditableMesh:RemoveUnused(): number
```

Removes vertices that no face uses. Returns how many.

### Clear

```lua
EditableMesh:Clear(): ()
```

Removes everything.

### ResetNormals

```lua
EditableMesh:ResetNormals(): ()
```

Makes every normal automatic again.

### GetVertices

```lua
EditableMesh:GetVertices(): { number }
```

All vertex ids.

### GetFaces

```lua
EditableMesh:GetFaces(): { number }
```

All face ids.

### GetPosition

```lua
EditableMesh:GetPosition(vertex: number): Vector3
```

Vertex position.

### SetPosition

```lua
EditableMesh:SetPosition(vertex: number, position: Vector3): ()
```

Vertex position.

### GetNormal

```lua
EditableMesh:GetNormal(vertex: number): Vector3?
```

Set normal. `nil` means smoothed automatically.

### SetNormal

```lua
EditableMesh:SetNormal(vertex: number, normal: Vector3?): ()
```

Set normal. `nil` means smoothed automatically.

### GetUV

```lua
EditableMesh:GetUV(vertex: number): Vector2
```

Texture coordinate, used by the part's `TextureID` and Material maps.

### SetUV

```lua
EditableMesh:SetUV(vertex: number, uv: Vector2): ()
```

Texture coordinate, used by the part's `TextureID` and Material maps.

### GetColor

```lua
EditableMesh:GetColor(vertex: number): (Color3, number)
```

Vertex color and alpha.

### SetColor

```lua
EditableMesh:SetColor(vertex: number, color: Color3, alpha: number?): ()
```

Vertex color and alpha.

### GetFaceVertices

```lua
EditableMesh:GetFaceVertices(face: number): { number }
```

The three vertex ids of a face.

### SetFaceVertices

```lua
EditableMesh:SetFaceVertices(face: number, vertices: { number }): ()
```

The three vertex ids of a face.

### GetAdjacentFaces

```lua
EditableMesh:GetAdjacentFaces(vertex: number): { number }
```

Faces that use the vertex.

### GetAdjacentVertices

```lua
EditableMesh:GetAdjacentVertices(vertex: number): { number }
```

Vertices that share a face with it.

### FindClosestVertex

```lua
EditableMesh:FindClosestVertex(point: Vector3): number?
```

The nearest vertex.

### FindVerticesWithinSphere

```lua
EditableMesh:FindVerticesWithinSphere(center: Vector3, radius: number): { number }
```

Vertices inside a sphere.

### FindClosestPointOnSurface

```lua
EditableMesh:FindClosestPointOnSurface(point: Vector3): (number?, Vector3?, Vector3?)
```

Face id, closest point and barycentric weights.

### RaycastLocal

```lua
EditableMesh:RaycastLocal(origin: Vector3, direction: Vector3): (number?, Vector3?, Vector3?)
```

Face id, hit point and barycentric weights. Uses mesh space, not world space.

### GetSize

```lua
EditableMesh:GetSize(): Vector3
```

Bounds of the vertices.

### GetCenter

```lua
EditableMesh:GetCenter(): Vector3
```

Bounds of the vertices.

### ToMesh

```lua
EditableMesh:ToMesh(): MeshPart
```

*Yields.*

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

## See also

- [Editable meshes and images › EditableMesh](../editable.md#editablemesh)
