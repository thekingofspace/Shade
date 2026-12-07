Draws a lens flare when a light is on screen: a glow around the light and, depending on `Style`, a star or a streak plus a row of colored ghosts along the line through the center of the screen.

Put it inside a part light ([PointLight](PointLight.md), [SpotLight](SpotLight.md), [SurfaceLight](SurfaceLight.md) or [PartLight](PartLight.md)) in [Workspace](Workspace.md), or inside the [TimeOfDay](TimeOfDay.md) for the sun (the moon takes over at night, at half strength). The first enabled LensFlare in each light is used.

The flare takes the light's color and gets weaker with distance, fading out at eight times the light's `Range`. Spot and surface lights only flare when the camera is inside their cone. The sun's flare fades as the sun sets and in dense fog. Flares fade out at the screen edge and, when `Occlusion` is on, while a part or terrain blocks the line from the camera to the light; the check is one raycast per flare per frame against the cached part tree. Up to 8 flares draw at once, the brightest first.

All flares are one batch of quads drawn additively over the scene before bloom, so bright flares also bloom. With no visible flare nothing is drawn.

`LightManager.LensFlaresEnabled = false` hides every flare and stops their occlusion raycasts.

## Properties

### Enabled

Hides the flare when `false`.

### Intensity

Brightness of the flare (0 to 10).

### Color

Tints the flare. It is multiplied by the light's color.

### Size

Size of the flare and its ghosts (0.05 to 10).

### GhostCount

How many ghosts to draw along the line through the screen center (0 to 8). `Glow` ignores it.

### Style

`Glow` draws only the glow and a soft star. `Ghosts`, the default, adds the ghosts. `Anamorphic` replaces the star with a long horizontal blue streak, like a cinema lens, and keeps the ghosts.

### Occlusion

Fades the flare out while something blocks the light. When `false` the flare shows through walls.

## Example

```lua
local flare = Instance.new("LensFlare")
flare.Style = Enum.LensFlareStyle.Anamorphic
flare.Intensity = 0.8
flare.Parent = game:GetService("LightingService").Skybox.TimeOfDay
```
