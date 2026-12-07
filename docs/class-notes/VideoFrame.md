Plays a video file inside a GUI.

`Video` takes a `.webm` or `.mkv` file from the assets folder with AV1 video and Opus or Vorbis audio, assigned with `AssetService:GetAsset`. Other codecs (H.264, VP8, VP9) are refused with a warning; convert them with ffmpeg. See [Video](../video.md) for the formats and the conversion command.

The video is drawn like an image: `ScaleType`, `ImageColor3`, `ImageTransparency`, `ResampleMode` and a [UICorner](UICorner.md) work as on an [ImageLabel](ImageLabel.md). The background (black by default) shows around a `Fit` video and before the first frame is ready. It works in a [ScreenGui](ScreenGui.md), a [SurfaceGui](SurfaceGui.md), a [BillboardGui](BillboardGui.md), a popup and a plugin widget.

A VideoFrame plays while the game runs. In Studio edit mode it shows the frame at `TimePosition` (the first frame) without playing. The sound mixes into the game's master bus like a [Sound](Sound.md), so [SoundService](SoundService.md) settings apply. Inside a SurfaceGui or BillboardGui on a part the sound is 3D, from that part.

Frames are decoded on a background thread only while the frame is visible or playing. A paused, visible video frees its decoder after 2 seconds and keeps showing its last frame; a hidden one frees its picture after 2 seconds.

## Properties

### Video

The video file to play.

### Playing

True while playing. Setting it to true continues from `TimePosition`; setting it to false pauses. Neither fires an event. It turns false by itself when the video ends without `Looped`.

### Looped

Start again from the beginning at the end, without a gap. Fires `DidLoop` each time.

### Volume

Loudness of the video's sound (0 to 10).

### PlaybackSpeed

Speed multiplier (0.1 to 4). The pitch of the sound changes with speed.

### TimePosition

Playback position in seconds. Set it to seek; the picture jumps to the frame at that time. Not saved, and does not fire `Changed`.

### TimeLength

Length of the video in seconds, once loaded.

### Resolution

Size of the video's pictures in pixels, once loaded.

### IsLoaded

True once the file has been opened and its length and resolution are known.

### ImageColor3

Tint multiplied with the video.

### ImageTransparency

0 is opaque, 1 is invisible.

### ResampleMode

`Default` filters smoothly. `Pixelated` keeps hard pixels.

### ScaleType

How the video fills the frame. `Fit` (the default) shows the whole picture at its own shape, `Crop` fills the frame and cuts off the edges, `Stretch` fills the frame and may squash the picture.

## Methods

### Play

Starts playing from the beginning, even if it is already playing. Fires `Played`.

### Pause

Pauses and keeps the position and the current picture. Fires `Paused`.

### Resume

Continues from the current position. At the end of the video it starts again from the beginning. Fires `Resumed`.

### Stop

Stops and rewinds to 0, showing the first frame. Fires `Stopped`.

## Events

### Played

`Play` was called.

### Paused

`Pause` was called.

### Resumed

`Resume` was called.

### Stopped

`Stop` was called.

### Ended

The video reached its end without `Looped`. `Playing` is now false and the last frame stays on screen.

### DidLoop

A looped video started again from the beginning.

### Loaded

The file was opened. `IsLoaded`, `TimeLength` and `Resolution` are set. Fires once per `Video` file.
