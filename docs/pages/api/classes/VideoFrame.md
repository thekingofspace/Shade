# VideoFrame

Plays a video file inside a GUI.

- **Inherits:** [BaseInstance](BaseInstance.md) › [GuiBase2d](GuiBase2d.md) › [GuiObject](GuiObject.md) › **VideoFrame**
- **Creatable:** `Instance.new("VideoFrame")`. Studio's Insert menu lists it under GUI.

`Video` takes a `.webm` or `.mkv` file from the assets folder with AV1 video and Opus or Vorbis audio, assigned with `AssetService:GetAsset`. Other codecs (H.264, VP8, VP9) are refused with a warning; convert them with ffmpeg. See [Video](../video.md) for the formats and the conversion command.

The video is drawn like an image: `ScaleType`, `ImageColor3`, `ImageTransparency`, `ResampleMode` and a [UICorner](UICorner.md) work as on an [ImageLabel](ImageLabel.md). The background (black by default) shows around a `Fit` video and before the first frame is ready. It works in a [ScreenGui](ScreenGui.md), a [SurfaceGui](SurfaceGui.md), a [BillboardGui](BillboardGui.md), a popup and a plugin widget.

A VideoFrame plays while the game runs. In Studio edit mode it shows the frame at `TimePosition` (the first frame) without playing. The sound mixes into the game's master bus like a [Sound](Sound.md), so [SoundService](SoundService.md) settings apply. Inside a SurfaceGui or BillboardGui on a part the sound is 3D, from that part.

Frames are decoded on a background thread only while the frame is visible or playing. A paused, visible video frees its decoder after 2 seconds and keeps showing its last frame; a hidden one frees its picture after 2 seconds.

Also has everything from [GuiObject](GuiObject.md): the properties, methods and events of GuiObject and the classes above it work on VideoFrame too. They are listed on those pages and not repeated here.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Video | [AssetRef](../datatypes.md#assetref)`?` (Video) | `nil` | The video file to play. |
| Playing | `boolean` | `false` | True while playing. Setting it to true continues from `TimePosition`; setting it to false pauses. Neither fires an event. It turns false by itself when the video ends without `Looped`. |
| Looped | `boolean` | `false` | Start again from the beginning at the end, without a gap. Fires `DidLoop` each time. |
| Volume | `number` | `1` | Loudness of the video's sound (0 to 10). |
| PlaybackSpeed | `number` | `1` | Speed multiplier (0.1 to 4). The pitch of the sound changes with speed. |
| TimePosition | `number` | `0` | Playback position in seconds. Set it to seek; the picture jumps to the frame at that time. Not saved, and does not fire `Changed`. |
| TimeLength | `number` | `0` | Length of the video in seconds, once loaded. *Read only.* *Not saved.* |
| Resolution | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Size of the video's pictures in pixels, once loaded. *Read only.* *Not saved.* |
| IsLoaded | `boolean` | `false` | True once the file has been opened and its length and resolution are known. *Read only.* *Not saved.* |
| ImageColor3 | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Tint multiplied with the video. |
| ImageTransparency | `number` | `0` | 0 is opaque, 1 is invisible. |
| ResampleMode | [Enum.ResamplerMode](../enums.md#resamplermode) | `Enum.ResamplerMode.Default` | `Default` filters smoothly. `Pixelated` keeps hard pixels. |
| ScaleType | [Enum.ScaleType](../enums.md#scaletype) | `Enum.ScaleType.Fit` | How the video fills the frame. `Fit` (the default) shows the whole picture at its own shape, `Crop` fills the frame and cuts off the edges, `Stretch` fills the frame and may squash the picture. |

## Methods

| Method | Description |
| --- | --- |
| [Play](#play)`(): ()` | Starts playing from the beginning, even if it is already playing. |
| [Pause](#pause)`(): ()` | Pauses and keeps the position and the current picture. |
| [Resume](#resume)`(): ()` | Continues from the current position. |
| [Stop](#stop)`(): ()` | Stops and rewinds to 0, showing the first frame. |

### Play

```lua
VideoFrame:Play(): ()
```

Starts playing from the beginning, even if it is already playing. Fires `Played`.

### Pause

```lua
VideoFrame:Pause(): ()
```

Pauses and keeps the position and the current picture. Fires `Paused`.

### Resume

```lua
VideoFrame:Resume(): ()
```

Continues from the current position. At the end of the video it starts again from the beginning. Fires `Resumed`.

### Stop

```lua
VideoFrame:Stop(): ()
```

Stops and rewinds to 0, showing the first frame. Fires `Stopped`.

## Events

| Event | Handler receives | Description |
| --- | --- | --- |
| [Played](#played) | nothing | `Play` was called. |
| [Paused](#paused) | nothing | `Pause` was called. |
| [Resumed](#resumed) | nothing | `Resume` was called. |
| [Stopped](#stopped) | nothing | `Stop` was called. |
| [Ended](#ended) | nothing | The video reached its end without `Looped`. |
| [DidLoop](#didloop) | nothing | A looped video started again from the beginning. |
| [Loaded](#loaded) | nothing | The file was opened. |

### Played

```lua
VideoFrame.Played: GameBindableInput<()>
```

The handler receives no arguments.

`Play` was called.

### Paused

```lua
VideoFrame.Paused: GameBindableInput<()>
```

The handler receives no arguments.

`Pause` was called.

### Resumed

```lua
VideoFrame.Resumed: GameBindableInput<()>
```

The handler receives no arguments.

`Resume` was called.

### Stopped

```lua
VideoFrame.Stopped: GameBindableInput<()>
```

The handler receives no arguments.

`Stop` was called.

### Ended

```lua
VideoFrame.Ended: GameBindableInput<()>
```

The handler receives no arguments.

The video reached its end without `Looped`. `Playing` is now false and the last frame stays on screen.

### DidLoop

```lua
VideoFrame.DidLoop: GameBindableInput<()>
```

The handler receives no arguments.

A looped video started again from the beginning.

### Loaded

```lua
VideoFrame.Loaded: GameBindableInput<()>
```

The handler receives no arguments.

The file was opened. `IsLoaded`, `TimeLength` and `Resolution` are set. Fires once per `Video` file.

## Inherited defaults

These inherited properties start with a different value on VideoFrame than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Active | [GuiObject](GuiObject.md) | `false` |
| BackgroundColor3 | [GuiObject](GuiObject.md) | `Color3.fromRGB(0, 0, 0)` |
| BackgroundTransparency | [GuiObject](GuiObject.md) | `0` |
| ClipsDescendants | [GuiObject](GuiObject.md) | `false` |
| Size | [GuiObject](GuiObject.md) | `UDim2.new(0, 320, 0, 180)` |

## Example

```lua
local videoFrame = Instance.new("VideoFrame")
```

## See also

- [GUI objects › VideoFrame](../gui-objects.md#videoframe)
- [Video › VideoFrame](../video.md#videoframe)
