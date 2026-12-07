# LightTexture

Projects an image through a light, like a gobo or a cookie: window frames, leaves, a flashlight lens, caustics.

- **Inherits:** [BaseInstance](BaseInstance.md) › **LightTexture**
- **Creatable:** `Instance.new("LightTexture")`. Studio's Insert menu lists it under Lights.
- **Parent:** Studio's Insert menu offers it inside a [Light](Light.md) or a [TimeOfDay](TimeOfDay.md).

Put it inside a [SpotLight](SpotLight.md), a [PointLight](PointLight.md) or a [PartLight](PartLight.md), or inside the [TimeOfDay](TimeOfDay.md) to texture the sun and the moon. The first enabled LightTexture with a `Texture` is used. Only the image's red channel is read: white lets the full light through and black blocks it.

- A SpotLight projects the image across its cone. Keep the image's border black, or light leaks past the edge of the cone.
- A PointLight or PartLight wraps the image around itself as a cube map, laid out as `Layout` says.
- The sun projects the image straight down its rays, repeated every `TileSize` studs when `Tiled` is on, or once around the world origin when it is off.
- A [SurfaceLight](SurfaceLight.md) uses it only while it casts shadows (it is then a spot light); without shadows it is a rectangle light and ignores it.

Light textures use Bevy's clustered decals, which need texture binding arrays. On GPUs without them (some mobile and older integrated GPUs, and macOS), the light shines without its texture and the Output warns once.

`LightManager.LightTexturesEnabled = false` turns every LightTexture off; lights then shine without them.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on LightTexture too. They are listed on those pages and not repeated here. LightTexture adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Turns the texture off when `false`. |
| Texture | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | The image to project. |
| Layout | [Enum.LightTextureLayout](../enums.md#lighttexturelayout) | `Enum.LightTextureLayout.CrossVertical` | How a point light's image is laid out as a cube map: `CrossVertical`, `CrossHorizontal`, `SequenceVertical` or `SequenceHorizontal`. Only point lights and part lights use it. |
| Tiled | `boolean` | `true` | Sun only: repeats the image across the world. When `false` it is drawn once. |
| TileSize | `number` | `64` | Sun only: how many studs one copy of the image covers (0.5 to 10000). |

## Example

```lua
local gobo = Instance.new("LightTexture")
gobo.Texture = AssetService:GetAsset("textures/window.png")
gobo.Parent = workspace.Lamp.SpotLight
```

## See also

- [Lighting › LightTexture](../lighting.md#lighttexture)
