A [Model](Model.md) inside an [OverlapBox](OverlapBox.md) that holds one layer of the world: the base layer, or a cut-out that shows only inside its region.

A LayerInstance can only be parented to an OverlapBox. Put parts, models and folders inside it; every part below it belongs to the layer.

The base layer (`IsBase`, named `Layer1` when the box is created) shows wherever no cut-out claims the point. Its region settings do nothing. It is locked: it can't be deleted, reparented or renamed, and `ClearAllChildren` on the box keeps it. Every other layer is a cut-out. Inside its region the cut-out's parts show and the base, plus any lower-priority cut-out, is cut away; outside it its parts are hidden. A cut-out with nothing in it leaves a hole.

The region is the layer's pivot (`CFrame`) and `Size`. Moving a layer moves only its region, never the parts inside it: `PivotTo`, `CFrame`, `Position` and Studio's move, rotate and scale handles on a selected cut-out all change the region alone (`ScaleTo` scales `Size`). Moving the OverlapBox, or a Model holding it, moves the parts and the regions together. Studio draws the region outline of a selected cut-out, and of every cut-out when the OverlapBox is selected.

## Properties

### IsBase

Read-only. `true` for the base layer. Each OverlapBox has exactly one: cloning the base layer on its own gives a cut-out, and a box loaded without a base layer gets a new empty one.

### CFrame

Center and rotation of the region in world space. It is the layer's pivot and is saved as `WorldPivot`.

### Position

Center of the region. Not saved; it is part of `CFrame`.

### Size

Size of the region in studs. For a sphere and a cylinder it is the bounding box, so unequal axes give an ellipsoid or an elliptic cylinder.

### Shape

`Box`, `Sphere` or `Cylinder` (upright along the region's Y axis).

### Priority

Where cut-outs overlap, the one with the higher priority owns the space. On a tie, the later sibling wins.

### EdgeWidth

Width, in studs, of the band around the region's surface where edge effects show. The band is centered on the surface: half of it lies inside the region, half outside. `0` (the default) draws no edge.

### EdgeColor

Color mixed into the surfaces of both layers inside the edge band, strongest on the region's surface.

### EdgeGlow

Light given off by the edge band, measured like a Material's `EmissiveStrength`. Values above 0 also feed the glow pass, so `20` or more gives a bright, blooming rim.

### EdgeFeather

`true` dithers the cut across the edge band instead of cutting cleanly at the region's surface, so the two layers mix into each other. Needs an `EdgeWidth` above 0.

### EdgeShader

A shader (`.shad` or `.shadcode`) that decides the edge band. Each pixel of either layer inside the band runs it; the output's `alpha` is how strongly the cut-out claims the pixel (above 0.5 it belongs to the cut-out, otherwise to the base) and its color, roughness, metalness and emissive replace the surface. Use `edge_info()` or the EdgeBand and EdgeRegion nodes to read where the pixel is in the band. See [Overlap boxes](../../overlap-boxes.md#edge-shaders). Needs an `EdgeWidth` above 0.

## Methods

### ContainsPoint

Returns whether `position` is inside the layer's region, whatever the other layers do. The base layer's region is its `CFrame` and `Size` too, though it has no effect.

### IsVisibleAt

Returns whether this layer owns `position`: for a cut-out, whether `position` is in its region and no higher-priority cut-out claims it; for the base layer, whether no cut-out claims it.

## Example

```lua
local hole = Instance.new("LayerInstance")
hole.Name = "Hole"
hole.Shape = Enum.LayerShape.Cylinder
hole.Size = Vector3.new(12, 6, 12)
hole.CFrame = CFrame.new(0, 0, 0)
hole.Parent = workspace.Ground
```
