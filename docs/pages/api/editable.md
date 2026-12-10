# Editable meshes and images

[EditableMesh](#editablemesh) and [EditableImage](#editableimage) let scripts build and change geometry and pixels while the game runs. They are ordinary instances: an EditableMesh is a part you put in Workspace, and an EditableImage is a GUI image you put in a ScreenGui. There is no separate "create, then wrap in a MeshPart" step.

Their contents are not saved with the scene.

## EditableMesh

A [MeshPart](world.md#meshpart) whose triangles you edit from Luau. Inherits from MeshPart, so it has `Position`, `CFrame`, `Color`, `Material`, `Anchored`, `CanCollide` and the rest.

- Vertex positions are in studs, relative to the part's `CFrame`.
- `Size` follows the size of the vertices while you edit. Set `Size` yourself to stretch the mesh instead.
- Vertex colors multiply the part's `Color`.
- Normals are smoothed from the faces around each vertex unless you set them.
- Collision: anchored meshes collide with their exact triangles, unanchored ones with their convex hull.
- Edits are gathered and applied once per frame, so adding thousands of vertices in a loop is fast. Rebuilding the collider costs more; turn `CanCollide` and `CanTouch` off for meshes you change every frame, so they get no collider at all (`CanCollide` alone still leaves a touch sensor that is rebuilt).

Vertices and faces are identified by numbers. Ids stay the same after you remove other vertices or faces.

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

A triangle's front face is the side where `a`, `b`, `c` go counter-clockwise.

### Methods

| Method | Returns | Description |
| --- | --- | --- |
| `AddVertex(position: Vector3)` | `number` | Adds a vertex and returns its id. |
| `RemoveVertex(vertex: number)` | `boolean` | Removes a vertex and every face that uses it. |
| `AddTriangle(a: number, b: number, c: number)` | `number` | Adds a face from three vertex ids and returns its id. |
| `RemoveFace(face: number)` | `boolean` | Removes a face. |
| `RemoveUnused()` | `number` | Removes vertices that no face uses. Returns how many. |
| `Clear()` | `()` | Removes everything. |
| `GetVertices()` | `{ number }` | All vertex ids. |
| `GetFaces()` | `{ number }` | All face ids. |
| `GetPosition(vertex)` / `SetPosition(vertex, position: Vector3)` | `Vector3` | Vertex position. |
| `GetNormal(vertex)` / `SetNormal(vertex, normal: Vector3?)` | `Vector3?` | Set normal. `nil` means smoothed automatically. |
| `ResetNormals()` | `()` | Makes every normal automatic again. |
| `GetUV(vertex)` / `SetUV(vertex, uv: Vector2)` | `Vector2` | Texture coordinate, used by the part's `TextureID` and Material maps. |
| `GetColor(vertex)` / `SetColor(vertex, color: Color3, alpha: number?)` | `(Color3, number)` | Vertex color and alpha. |
| `GetFaceVertices(face)` / `SetFaceVertices(face, { a, b, c })` | `{ number }` | The three vertex ids of a face. |
| `GetAdjacentFaces(vertex)` | `{ number }` | Faces that use the vertex. |
| `GetAdjacentVertices(vertex)` | `{ number }` | Vertices that share a face with it. |
| `FindClosestVertex(point: Vector3)` | `number?` | The nearest vertex. |
| `FindVerticesWithinSphere(center: Vector3, radius: number)` | `{ number }` | Vertices inside a sphere. |
| `FindClosestPointOnSurface(point: Vector3)` | `(number?, Vector3?, Vector3?)` | Face id, closest point and barycentric weights. |
| `RaycastLocal(origin: Vector3, direction: Vector3)` | `(number?, Vector3?, Vector3?)` | Face id, hit point and barycentric weights. Uses mesh space, not world space. |
| `GetSize()` / `GetCenter()` | `Vector3` | Bounds of the vertices. |
| `ToMesh()` | [MeshPart](world.md#meshpart) | A plain MeshPart with a copy of the geometry. Not parented. Yields while the copy is made on a background thread. |

`workspace:Raycast` hits EditableMeshes like any other part.

### MeshPart:ToEditable

`MeshPart:ToEditable(): EditableMesh`

Returns a new EditableMesh with a copy of the MeshPart's geometry and properties. It is not parented. It yields while the copy is made, and while the mesh file loads if it isn't loaded yet.

To only read the faces, without making a copy, use [MeshPart:GetTriangles](world.md#gettriangles): it returns each triangle's corners and normal in world space.

```lua
local editable = workspace.Statue:ToEditable()
for _, vertex in editable:GetVertices() do
	local position = editable:GetPosition(vertex)
	editable:SetPosition(vertex, position + Vector3.new(0, math.sin(position.X) * 0.2, 0))
end
editable.Parent = workspace
workspace.Statue:Destroy()
```

## EditableImage

An [ImageLabel](gui-objects.md#imagelabel) whose pixels you draw from Luau. Inherits from ImageLabel, so `ScaleType`, `ImageColor3`, `ImageTransparency`, `ResampleMode` and the GuiObject properties work as usual. The background is transparent by default.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Resolution | [Vector2](datatypes.md#vector2) | `256, 256` | Size of the pixel buffer. Setting it resizes, like `Resize`. Up to 4096 on each side. |

Positions are in pixels from the top-left corner. `transparency` arguments go from 0 (solid) to 1 (invisible). `combineType` is an [Enum.ImageCombineType](enums.md#imagecombinetype): `BlendSourceOver` (default) blends on top, `Overwrite` replaces pixels, `Add` brightens and `Multiply` darkens.

```lua
local canvas = Instance.new("EditableImage")
canvas.Size = UDim2.fromOffset(320, 200)
canvas:Resize(Vector2.new(320, 200))
canvas:Fill(Color3.fromRGB(20, 24, 32))
canvas:DrawRectangle(Vector2.new(16, 16), Vector2.new(90, 60), Color3.fromRGB(230, 80, 70))
canvas:DrawCircle(Vector2.new(170, 50), 34, Color3.fromRGB(80, 190, 255), 0.2)
canvas:DrawLine(Vector2.new(16, 110), Vector2.new(300, 90), Color3.fromRGB(255, 220, 90), 0, nil, 4)
canvas:DrawText("Score: 120", Vector2.new(16, 130), 28, Color3.new(1, 1, 1), 0, true)
canvas.Parent = game:GetService("GameUI").HUD
```

### Methods

| Method | Returns | Description |
| --- | --- | --- |
| `DrawRectangle(position: Vector2, size: Vector2, color: Color3, transparency: number?, combineType?)` | `()` | Filled rectangle. |
| `DrawCircle(center: Vector2, radius: number, color: Color3, transparency: number?, combineType?)` | `()` | Filled, smooth-edged circle. |
| `DrawLine(from: Vector2, to: Vector2, color: Color3, transparency: number?, combineType?, thickness: number?)` | `()` | Line with round ends. Thickness defaults to 1. |
| `DrawImage(position: Vector2, image: EditableImage, combineType?)` | `()` | Copies another EditableImage onto this one. |
| `DrawText(text: string, position: Vector2, textSize: number, color: Color3, transparency: number?, bold: boolean?, combineType?)` | `Vector2` | Draws text in the built-in font. `\n` starts a new line. `textSize` is capped at 1024. Returns the size of the text. |
| `Fill(color: Color3, transparency: number?)` | `()` | Sets every pixel. |
| `Clear()` | `()` | Makes every pixel transparent. |
| `GetPixel(position: Vector2)` | `(Color3, number)` | Color and transparency of one pixel. |
| `SetPixel(position: Vector2, color: Color3, transparency: number?)` | `()` | Sets one pixel. |
| `ReadPixelsBuffer(position: Vector2, size: Vector2)` | `buffer` | RGBA bytes of an area, 4 per pixel, row by row. |
| `WritePixelsBuffer(position: Vector2, size: Vector2, pixels: buffer)` | `()` | Writes RGBA bytes into an area. |
| `Resize(size: Vector2)` | `()` | Changes the resolution. Pixels that still fit are kept. |
| `ToImage()` | [ImageLabel](gui-objects.md#imagelabel) | A plain ImageLabel showing a copy of the pixels. Not parented. |

```lua
local pixels = canvas:ReadPixelsBuffer(Vector2.new(0, 0), Vector2.new(4, 4))
for index = 0, buffer.len(pixels) - 1, 4 do
	buffer.writeu8(pixels, index, 255 - buffer.readu8(pixels, index))
end
canvas:WritePixelsBuffer(Vector2.new(0, 0), Vector2.new(4, 4), pixels)
```

### ImageLabel:ToEditable and TextLabel:ToEditable

`ImageLabel:ToEditable(): EditableImage` returns an EditableImage with the label's properties and its image's pixels. It yields while the image file loads.

`TextLabel:ToEditable(): EditableImage` draws the label's background and text into a new EditableImage at the label's current on-screen size. Use it to turn text into pixels you can paint on.

Both return unparented images.
