# Discord Rich Presence

Shows what the player is doing on their Discord profile ("Playing Your Game · Exploring the caves · 12:04 elapsed"). The package adds one service, `DiscordService`, that talks to the Discord app running on the player's computer. It needs no Discord SDK, and it does nothing on servers.

## Setup

1. Open the [Discord Developer Portal](https://discord.com/developers/applications) and choose **New Application**. The application's name is the game name Discord shows ("Playing **Name**").
2. Optional: under **Rich Presence > Art Assets**, upload images (at least 512×512) and give each a key, for example `logo` or `cave`. Use those keys as `LargeImage` and `SmallImage`. New images can take a few minutes to show up.
3. Copy the **Application ID** from **General Information**.
4. In Studio, select **DiscordService** in the Explorer and paste the ID into its `ApplicationId` property. Scripts can also set it: `DiscordService.ApplicationId = "123456789012345678"`.

## Usage

```lua
local DiscordService = game:GetService("DiscordService")

DiscordService:SetActivity({
	Details = "Exploring",
	State = "Crystal Caves",
	LargeImage = "logo",
	LargeText = "My Game",
	SmallImage = "cave",
	SmallText = "Level 3",
	Elapsed = true,
	PartySize = 1,
	PartyMax = 4,
	Buttons = {
		{ Label = "Play", Url = "https://example.com/play" },
	},
})

DiscordService:GetPropertyChangedSignal("Connected"):Connect(function()
	print("Discord connected:", DiscordService.Connected)
end)

DiscordService:ClearActivity()
```

| Field | Meaning |
| --- | --- |
| `Details` | First line under the game name. 2 to 128 characters. |
| `State` | Second line. 2 to 128 characters. |
| `LargeImage`, `SmallImage` | An art asset key from the Developer Portal, or an `https://` image URL. |
| `LargeText`, `SmallText` | Tooltip of each image. |
| `StartTimestamp`, `EndTimestamp` | Unix time in seconds (milliseconds work too). Discord shows "elapsed" from a start, or "left" until an end. |
| `Elapsed` | `true` shows the time since the first `SetActivity` with `Elapsed` (kept until `ClearActivity` or until Play stops in Studio). |
| `PartySize`, `PartyMax` | "(1 of 4)". Set both. |
| `Buttons` | Up to two `{ Label, Url }` buttons. Labels up to 32 characters, URLs must be `http(s)`. Discord doesn't show your own buttons to you; check them from another account. |

Unknown fields and wrong types are errors, so typos show up in the Output.

`SetActivity` never waits. The update goes to a background thread that connects to Discord, sends it and keeps at most 5 updates per 20 seconds (Discord's limit; newer calls replace queued ones). If Discord isn't running, the Output gets one warning and the activity appears as soon as Discord starts. `Connected` turns true once Discord accepted the connection. On Linux the thread checks the connection every 5 seconds, so when Discord quits `Connected` turns false and the activity comes back by itself when Discord restarts; on Windows a closed Discord is noticed at the next `SetActivity` or `ClearActivity`. Studio clears the activity when Play stops; a game's activity disappears when the game closes.

## How it works

Discord listens on a local socket: `discord-ipc-0` to `discord-ipc-9` under `$XDG_RUNTIME_DIR`, `$TMPDIR`, `$TMP`, `$TEMP` or `/tmp` on Linux (plus the Flatpak and Snap folders `app/com.discordapp.Discord`, `.flatpak/com.discordapp.Discord/xdg-run` and `snap.discord`), and the named pipe `\\.\pipe\discord-ipc-N` on Windows. The package sends a handshake with the Application ID, then `SET_ACTIVITY` frames. Everything runs on the `shade-discord` thread; the main thread only reads a flag and prints messages.

## Troubleshooting

- **"Discord isn't running"**: start the Discord desktop app (the browser version has no local socket). A Flatpak or Snap Discord must be allowed to create its socket; the default installs do.
- **"Discord refused ApplicationId"**: the ID is wrong. Copy it again from General Information.
- **Nothing shows**: check Discord's **Settings > Activity Privacy > Share your detected activities with others**.
