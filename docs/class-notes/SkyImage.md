Replaces the generated sky with your own images.

Put it inside the [Skybox](Skybox.md). The engine uses the first enabled SkyImage that has an image set. Give it either one equirectangular panorama (`Panorama`: a 2:1 `.hdr`, `.exr`, `.png` or `.jpg`, such as an HDRI) or six cube faces (`Right`, `Left`, `Top`, `Bottom`, `Front` and `Back`). When `Panorama` is set, the faces are ignored; a missing face is drawn black.

Faces are the views from inside the cube: `Front` is what you see looking along -Z (a new camera's look direction), `Right` looking along +X, and `Top` looking up with `Front` at the bottom edge of the image. The center of a panorama faces `Front`.

The images are decoded and turned into a cube map on a worker thread, so the sky keeps its generated look for a moment after you set them. Faces are scaled to at most 1024 pixels; HDR images keep their full brightness range. The images are released when the SkyImage is disabled or removed.

[TimeOfDay](TimeOfDay.md) still moves the sun, sets the sunlight and the exposure, so turn `ClockTime` and `Rotation` until the sunlight matches the image. [Clouds](Clouds.md) layers and [VolumetricClouds](VolumetricClouds.md) still draw over it.

With `Realistic` lighting, an active SkyImage replaces the physical atmosphere: the sky, its sun disk and the atmosphere's reflections are switched off while it is shown.

## Properties

### Enabled

Turns the image off and brings back the generated sky.

### Panorama

An equirectangular image (twice as wide as tall) wrapped around the whole sky. Takes priority over the six faces.

### Rotation

Turns the image around the vertical axis, in degrees (0 to 360). Lighting from the image turns with it.

### Tint

Multiplies the image color.

### Brightness

Multiplies the image brightness on screen (0 to 10).

### Right

Cube face seen looking along +X.

### Left

Cube face seen looking along -X.

### Top

Cube face seen looking straight up, with `Front` at its bottom edge.

### Bottom

Cube face seen looking straight down, with `Front` at its top edge.

### Front

Cube face seen looking along -Z.

### Back

Cube face seen looking along +Z.

### UseForLighting

Lights the scene from the image: reflections and ambient light come from a filtered copy of it (Bevy's generated environment map), and the flat ambient light drops to a small fill. In that copy the sun and other very bright spots are capped at 24 times the image's median brightness, so shiny parts don't sparkle; direct sunlight still comes from [TimeOfDay](TimeOfDay.md). The copy is filtered on the GPU once, when the image or this setting changes, so it costs nothing per frame afterwards. When `false`, ambient light works as without a SkyImage. `LightManager.SkyLightingEnabled = false` turns this off for every sky image and frees the lighting maps.

### LightingBrightness

Multiplies the light that comes from the image (0 to 10). Raise it for dim LDR images, lower it for bright HDRIs. `LightManager.AmbientBrightness` also scales it.

### ShowSun

Draws the generated sun disk, its glow and rays on top of the image. Off by default because most sky images already contain the sun.

### ShowMoon

Draws the generated moon on top of the image.

### ShowStars

Draws the generated stars on top of the image at night.

### ApplyFog

Lets the [Atmosphere](Atmosphere.md) haze cover the image near the horizon, and dense fog cover all of it, like the generated sky. Turn it off to show the image untouched.

## Example

```lua
local AssetService = game:GetService("AssetService")
local sky = Instance.new("SkyImage")
sky.Panorama = AssetService:GetAsset("skies/meadow.hdr")
sky.Rotation = 120
sky.LightingBrightness = 0.8
sky.Parent = game:GetService("LightingService").Skybox
```
