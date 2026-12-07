# Video

A [VideoFrame](classes/VideoFrame.md) plays a video file inside a GUI: on the screen, on a part's surface or in a billboard. This page covers the file formats, converting videos with ffmpeg, the VideoFrame class and how playback works.

## Supported files

Shade decodes video itself, in pure Rust, so games need no codec libraries on Windows or Linux. It plays one combination of royalty-free codecs:

| | Supported |
| --- | --- |
| Container | WebM (`.webm`) or Matroska (`.mkv`) |
| Video | AV1, 8-bit or 10-bit, 4:2:0, 4:2:2, 4:4:4 or grayscale |
| Audio | Opus or Vorbis, any channel count (mixed down to stereo). Optional. |

Files with H.264, H.265, VP8 or VP9 video, MP4 or MOV containers, or AAC or MP3 audio are not played: the VideoFrame stays on its background and a warning names the codec. Convert them first.

### Converting with ffmpeg

This turns any video ffmpeg can read into a file Shade plays:

```
ffmpeg -i input.mp4 -c:v libsvtav1 -preset 6 -crf 32 -pix_fmt yuv420p -g 120 -vf "scale='min(1280,iw)':-2" -c:a libopus -b:a 128k output.webm
```

- `-c:v libsvtav1 -preset 6 -crf 32` encodes AV1. A lower `-crf` gives better pictures and bigger files; a lower `-preset` encodes slower and smaller. `-c:v libaom-av1 -cpu-used 6 -crf 32` also works.
- `-pix_fmt yuv420p` keeps 8-bit 4:2:0, the fastest to decode.
- `-g 120` puts a keyframe at least every 120 frames (4 seconds at 30 fps). Seeking decodes from the keyframe before the target, so shorter gaps make `TimePosition` jumps faster.
- `-vf "scale='min(1280,iw)':-2"` limits the width to 1280 pixels. Decoding runs on the CPU, so 720p plays smoothly on most machines; 1080p at 30 fps needs a recent 4-core CPU.
- `-c:a libopus -b:a 128k` encodes the sound as Opus. Use `-an` to drop the sound, or `-c:a libvorbis -q:a 5` for Vorbis.

Put the result in the project's `assets` folder. Compiled games pack it with the other assets.

### Memory

A playing or visible VideoFrame keeps the whole compressed file in memory (VideoFrames showing the same file share it), plus a few decoded pictures. Keep game videos short or at a moderate bitrate: a minute of 720p AV1 at the command above is around 5 to 15 MB.

## VideoFrame

A [GuiObject](gui-objects.md#guiobject) that shows a video. Inherits all GuiObject properties. Created with `Instance.new("VideoFrame")` or Studio's Insert menu (GUI).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Video | [AssetRef](datatypes.md#assetref) | `nil` | The `.webm` or `.mkv` file. Set it with `AssetService:GetAsset`, or in Studio by pressing the field and clicking the file in the Assets panel. |
| Playing | boolean | `false` | True while playing. Setting it continues from `TimePosition` (true) or pauses (false) without firing events. Turns false when the video ends. |
| Looped | boolean | `false` | Start again at the end, without a gap. |
| Volume | number | `1` | Loudness of the sound (0 to 10). |
| PlaybackSpeed | number | `1` | Speed (0.1 to 4). The sound's pitch follows the speed. |
| TimePosition | number | `0` | Position in seconds. Set it to seek. Not saved. |
| TimeLength | number | `0` | Read only. Length in seconds, once loaded. |
| Resolution | [Vector2](datatypes.md#vector2) | `(0, 0)` | Read only. Picture size in pixels, once loaded. |
| IsLoaded | boolean | `false` | Read only. True once the file is open. |
| ImageColor3 | [Color3](datatypes.md#color3) | white | Tint multiplied with the picture. |
| ImageTransparency | number | `0` | 0 is opaque, 1 is invisible. |
| ResampleMode | [Enum.ResamplerMode](enums.md#resamplermode) | `Default` | `Pixelated` keeps hard pixels. |
| ScaleType | [Enum.ScaleType](enums.md#scaletype) | `Fit` | `Fit`, `Crop` or `Stretch`, as on an [ImageLabel](gui-objects.md#imagelabel). |

A new VideoFrame is 320 by 180 pixels with a black background, so a `Fit` video is letterboxed in black. A [UICorner](gui-modifiers.md#uicorner) rounds the picture.

| Method | Description |
| --- | --- |
| `Play()` | Start from the beginning. Fires `Played`. |
| `Pause()` | Pause and keep the picture. Fires `Paused`. |
| `Resume()` | Continue from `TimePosition` (from the beginning after the end). Fires `Resumed`. |
| `Stop()` | Stop and rewind to the first frame. Fires `Stopped`. |

| Event | Fires when |
| --- | --- |
| `Played`, `Paused`, `Resumed`, `Stopped` | The matching method was called. |
| `Ended` | The video reached its end without `Looped`. The last frame stays on screen. |
| `DidLoop` | A looped video started again. |
| `Loaded` | The file was opened; `TimeLength` and `Resolution` are set. Once per file. |

## How playback works

- **Timing.** A background thread reads the file, decodes a few frames ahead and decodes the sound. Each frame Shade shows the newest picture whose time has come and skips pictures that are already late, so a slow machine drops frames instead of falling behind. When the video has sound, the picture follows the sound's clock.
- **Sound.** The sound plays through the game's audio mixer: [SoundService](services/SoundService.md)'s `SoundDampeningMode` and `PlayWhenUnfocused` apply. A VideoFrame in a SurfaceGui or BillboardGui that sits on a part (or has a part as `Adornee`) plays its sound in 3D from that part, at full volume within 10 studs and silent beyond 100, and is occluded when `SoundService.SoundOcclusion` is on. Everywhere else the sound is flat.
- **Edit mode.** In Studio, outside Play, a VideoFrame shows the picture at `TimePosition` (normally the first frame) and does not play or make sound.
- **Hidden videos.** Nothing is decoded for a VideoFrame that is not drawn and not playing. A playing VideoFrame that is hidden keeps its clock and its sound but skips converting pictures. Its picture is freed 2 seconds after it stopped being drawn. A paused VideoFrame on screen frees its decoder after 2 seconds and keeps the last picture.
- **Destroying.** Destroying a VideoFrame, or leaving the scene, stops its sound and frees everything at once.

## Example

```lua
local AssetService = game:GetService("AssetService")

local screen = Instance.new("ScreenGui")
screen.Parent = game:GetService("GameUI")

local video = Instance.new("VideoFrame")
video.Size = UDim2.fromScale(0.6, 0.6)
video.Position = UDim2.fromScale(0.5, 0.5)
video.AnchorPoint = Vector2.new(0.5, 0.5)
video.Video = AssetService:GetAsset("videos/intro.webm")
video.Parent = screen

video.Loaded:Wait()
print("intro is", video.TimeLength, "seconds at", video.Resolution)

video.Ended:Connect(function()
	screen:Destroy()
end)
video:Play()
```

A looping screen on a part:

```lua
local part = workspace.Billboard
local surface = Instance.new("SurfaceGui")
surface.Face = Enum.NormalId.Front
surface.Parent = part

local video = Instance.new("VideoFrame")
video.Size = UDim2.fromScale(1, 1)
video.ScaleType = Enum.ScaleType.Crop
video.Video = game:GetService("AssetService"):GetAsset("videos/ad.webm")
video.Looped = true
video.Volume = 0.6
video.Parent = surface
video:Play()
```
