# Overlap boxes

An [OverlapBox](api/classes/OverlapBox.md) keeps several versions of the same place in the same space and shows one of them at each point. The base layer shows everywhere; each cut-out layer shows only inside its region (a box, sphere or cylinder) and cuts the base away there. Moving a region is cheap, so you can sweep a sphere through a level and reveal what is underneath, open a hole in a floor, or look into a wall.

## Setting one up

1. Insert an **OverlapBox** into Workspace (the Insert menu lists it under Rendering). It comes with two [LayerInstance](api/classes/LayerInstance.md) children: `Layer1`, the base layer, and `Layer2`, a cut-out.
2. Move the normal version of the area into `Layer1`. Models, folders and parts are all fine; every part below a layer belongs to it.
3. Move the other version into `Layer2`. It disappears: a cut-out's parts only show inside its region.
4. Select `Layer2` in the Explorer. Studio draws its region outline; the move, rotate and scale handles now change only the region, not the parts inside it. Drag it over the area and the second version shows through.

`Layer1` is locked: it can't be deleted, moved out of the box or renamed, and Studio writes the reason to the Output when you try. Add more cut-outs with Insert → LayerInstance on the OverlapBox; Studio places the new region in front of the camera.

A cut-out with nothing in it is a void: inside its region nothing of the box shows at all, which is how you cut a hole.

## Moving regions from scripts

A layer's region is its pivot, so `CFrame`, `Position`, `PivotTo` and `Size` move and resize it without touching its parts:

```lua
local reveal = workspace.Ruins.Layer2
reveal.Shape = Enum.LayerShape.Sphere
reveal.Size = Vector3.new(24, 24, 24)

game:GetService("RunService").Heartbeat:BindAction("reveal", function()
	reveal.Position = workspace.Character.Root.Position
end)
```

To move a whole OverlapBox with its contents, move the box (or a Model holding it): the parts and every region move together.

## Overlapping cut-outs

When cut-out regions overlap, the one with the higher `Priority` owns the shared space. On a tie the later sibling wins. `GetLayerAt(position)` on the box tells you which layer owns a point, and `layer:IsVisibleAt(position)` whether a given layer shows there.

## Edges

Each cut-out can mark its boundary. `EdgeWidth` is the width of a band, in studs, centered on the region's surface. Inside it:

- `EdgeColor` is mixed into both layers' surfaces, strongest on the region's surface.
- `EdgeGlow` makes the band give off light and bloom, on the same scale as a Material's `EmissiveStrength`.
- `EdgeFeather` dithers the cut across the band, so the two layers mix instead of meeting at a hard line.

```lua
reveal.EdgeWidth = 1.5
reveal.EdgeColor = Color3.fromRGB(120, 200, 255)
reveal.EdgeGlow = 25
```

## Edge shaders

For anything else, give the layer an `EdgeShader`: a normal `.shadcode` or `.shad` file. It runs for every pixel of either layer inside the edge band. Its `alpha` decides who owns the pixel: above 0.5 the cut-out shows there, otherwise the base. Its color, roughness, metalness and emissive replace the surface that shows. The edge band must be wide enough for the effect: `EdgeWidth` of 2 to 4 studs suits a dissolve.

In Studio, press the `EdgeShader` field and click the file in the Assets panel. From a script, assign it through AssetService:

```lua
reveal.EdgeWidth = 4
reveal.EdgeShader = game:GetService("AssetService"):GetAsset("Shaders/Dissolve.shadcode")
```

In a code shader, `edge_info()` describes where the pixel sits:

| Field | Type | Meaning |
| --- | --- | --- |
| `distance` | `f32` | Position across the band, 0 on its inner side (in the region) to 1 on its outer side. |
| `signed` | `f32` | Distance to the region's surface in studs, negative inside. |
| `inside` | `f32` | 1 inside the region, else 0. |
| `cut_out` | `f32` | 1 when the surface being drawn belongs to the cut-out layer, 0 for the base. |
| `claim` | `f32` | The plain cut's ownership (1 inside, 0 outside). Return it as `alpha` for a normal cut. |
| `center`, `size` | `vec3<f32>` | The region's center and size in studs. |
| `shape` | `f32` | 0 Box, 1 Sphere, 2 Cylinder. |
| `local` | `vec3<f32>` | The pixel in region space, -0.5 to 0.5 inside. |
| `color`, `glow` | `vec3<f32>`, `f32` | The layer's `EdgeColor` and `EdgeGlow`. |

A dissolve with a burning rim:

```wgsl
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let edge = edge_info();
    let noise = shade_fbm3(input.position * 0.6, 3);
    out.alpha = select(0.0, 1.0, edge.distance < noise);
    let rim = 1.0 - smoothstep(0.0, 0.06, abs(edge.distance - noise));
    out.emissive = out.emissive + edge.color * rim * 40.0;
    return out;
}
```

A glowing rim that keeps the clean cut:

```wgsl
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let edge = edge_info();
    out.alpha = edge.claim;
    let rim = 1.0 - smoothstep(0.0, 0.25, abs(edge.signed));
    out.emissive = out.emissive + edge.color * rim * 30.0;
    return out;
}
```

In a graph shader, the **EdgeBand** node (Distance, Signed, Inside, CutOut, Claim) and the **EdgeRegion** node (Center, Size, Shape, Local, Color, Glow) give the same values; connect Claim, or your own mask, to the output's Alpha.

Keep `alpha` a function of the position, the time and `edge_info()` only, never of the surface (normal, UV, color): both layers run the shader at the same point and must agree on who owns it, or a pixel may show both layers or neither. Edge shaders use their parameters' default values and have no image textures (`texture()` reads white). They apply to parts drawn with the standard look; parts whose Material has a `Shader` get the edge color, glow and feathering but not the edge shader. Changing which edge shaders are in use recompiles the part shaders once.

## Physics, raycasts and queries

With `ClipCollisions` (on by default), contact points that fall where a part's layer is hidden are dropped, so a ball rolls on a cut-out's floor inside its region and falls through it outside. `Touched` follows the clipped contacts.

`workspace:Raycast`, `BulkRaycastAsync`, `Mouse.Hit`, clicks on [InputSinkDetectors](api/classes/InputSinkDetector.md) and Studio picking skip the hidden parts of every part: a ray passes through a base wall inside a cut-out's region and hits whatever the cut-out has there.

Physics, raycasts and `GetLayerAt` use the hard region boundary. They ignore `EdgeFeather` and what an edge shader does with `alpha`.

Area queries (`GetPartBoundsInBox`, `GetPartBoundsInRadius`, `GetPartsInPart`) are **not** clipped: they find parts by their full shape whatever layer shows. Use `overlapBox:IsPointVisible(part, position)` to filter their results.

## What else is clipped

Every part kind (blocks, balls, cylinders, wedges, MeshParts, EditableMeshes, unions), Texture and Shadable overlays, shadows, [Highlight](api/classes/Highlight.md) outlines and fills, [NaniteGroup](api/classes/NaniteGroup.md) members at any detail, [EffectMedium](api/classes/EffectMedium.md) volumes and [FogVolumes](api/classes/FogVolume.md) inside a layer follow the cut. Static batching still merges plain parts, one batch per layer.

### Fog

Fog in the base layer clears inside a cut-out, and fog in a cut-out only fills its region, so a sphere that follows the player can carry a clear bubble through a foggy level, and light beams stop at its surface:

```lua
local area = workspace.Marsh
local bubble = area.Layer2
bubble.Shape = Enum.LayerShape.Sphere
bubble.Size = Vector3.new(30, 30, 30)
bubble.EdgeWidth = 4

local haze = Instance.new("FogVolume")
haze.Size = Vector3.new(160, 40, 160)
haze.FollowCamera = true
haze.Density = 0.008
haze.Noise = 0.5
haze.Parent = area:GetBaseLayer()

game:GetService("RunService").Heartbeat:BindAction("bubble", function()
	bubble.Position = workspace.Character.Root.Position
end)
```

A FogVolume's cut is baked into its density texture on a worker thread rather than tested per pixel, so it trails a moving region by a frame or so and its edge fades over at least about one texel (`Size` / 64 along the longest axis, for big boxes). `EdgeWidth` widens the fade; the other edge settings don't apply to fog. Keep the fog thin across its box, as in the example, or the half-cleared fog at the bubble's edge glows. See [FogVolume](api/classes/FogVolume.md#in-an-overlapbox).

## Limits and cost

- At most 64 enabled OverlapBoxes and 64 cut-out layers are active at once; extra cut-out layers are hidden and a warning is logged.
- A part follows only its nearest LayerInstance: OverlapBoxes inside a layer of another box don't combine.
- Moving or resizing a region doesn't rebuild meshes, materials, physics bodies or the raycast tree; it updates one small GPU buffer. Parts outside every OverlapBox cost nothing extra.
- Parts in a layer are drawn with the alpha-mask path so their shadows can be cut too, and each pixel tests the box's cut-out regions, so very many overlapping cut-outs over a large area cost more GPU time.
- A FogVolume in a layer rebakes its density texture on a worker whenever a region that reaches it, the volume itself or its noise moves. FogVolumes that no region reaches cost nothing extra.
