# Building games

Studio compiles a project into a standalone game and an optional headless server for Windows and Linux. This page covers the compile settings, what a build contains, how to run the player and server, project Rust extensions, and cross-compiling for Windows.

## What you need

The [Requirements](getting-started.md#requirements) on the Getting started page list everything, with install commands. In short:

- Stable Rust and cargo, installed with rustup. The Shade installer can install it (**Install Rust (rustup + cargo)**, or `shade_installer --update --install-rust`). Studio runs the cargo named in the `CARGO` environment variable, which `cargo run` sets, else `cargo` from `PATH`, else the one in `~/.cargo/bin` (`%USERPROFILE%\.cargo\bin`, or `$CARGO_HOME/bin`). The cargo it finds is run with its own folder added to `PATH`, so rustup's `rustc` is found too.
- A C/C++ compiler: `cc` and `c++` on Linux, plus `pkg-config` and Bevy's development packages (ALSA, udev); MinGW-w64 `gcc` and `g++` on Windows, because Shade builds Windows games for `x86_64-pc-windows-gnu`. When `gcc` isn't on `PATH`, Studio adds `C:\msys64\mingw64\bin` or `C:\mingw64\bin` to cargo's `PATH` if it has `gcc.exe`.
- The Shade engine source. Studio uses the source it was built from. To use another copy, set **Settings > Studio > Engine source**.
- For Windows builds on Linux, the Windows target and a MinGW-w64 cross compiler. See [Cross-compiling for Windows](#cross-compiling-for-windows).

Before it builds, Compile (and Reload Extensions) checks these. Without cargo it stops with a message that points to the installer's Rust option and [rustup.rs](https://rustup.rs). When the target platform's Rust target is missing it stops with the `rustup target add` command. A missing C compiler or MinGW-w64 is a warning in the Output with the install command, because cargo may still find another compiler (for example through `CC`/`CXX`).

## Compiling from Studio

| Where | What it does |
| --- | --- |
| **Home > Compile** or **File > Compile** | Builds for the platforms ticked in Settings > Compile. |
| **Home > Compile To…** | Builds for Windows, Linux, or Windows + Linux once, without changing the settings. |
| **Settings > Compile > Apply and Compile** | Saves the settings, then builds. |

Compile saves the project first. It cannot start during Play or while another compile runs. Progress shows in the Output panel with a `[Compile]` prefix: cargo's `Compiling` and `Finished` lines, errors, and a `Built <folder>` line for each result. The status line then says `Compiled N build(s)`. If something fails, Studio shows the error in a dialog.

The first build compiles the whole engine for that platform and takes a while. Later builds are incremental. Cargo's build files go to `target/shade-build/` inside the engine source.

That folder is stamped with the engine source's version (`target/shade-build/shade-version`). Cargo never deletes old build files, so after you update Shade, the first Compile or Reload Extensions deletes the previous version's build cache before it builds, and the Output says how much space it freed. That build compiles everything again; later ones are incremental as usual.

**Project > Open Build Folder** opens the output folder.

## Settings

The **Compile** tab of the Settings window, and two fields on the **Project** tab, control the build. They are saved under `settings` in `project.shade`.

| Setting | `project.shade` field | Default | Meaning |
| --- | --- | --- | --- |
| Platforms | `compile.windows`, `compile.linux` | the platform Studio runs on | Which platforms to build. At least one is needed. |
| Optimized release build | `compile.release` | on | Builds with `--release` and thin LTO. Off uses the debug profile, which builds faster: opt-level 1 for the build crate and opt-level 3 for its dependencies. |
| Also build the server | `compile.include_server` | on | Also packages a headless server. |
| Ship environment key with server | `compile.include_environment_key` | off | Copies the environment key into the server build. |
| Output folder | `compile.output_directory` | `build` | Where builds go, relative to the project. |
| Game name | `game_name` | the project name | Name of the executables. Characters other than letters, digits, `_`, `-` and spaces become `_`, then spaces are removed. |
| Version | `version` | `0.1.0` | The build's version. A leading `v` is dropped. It must be a version cargo accepts, such as `1.2.0`. |
| Icon | `icon` | none | An image under `assets/` shown as the game window's icon (Windows and X11). The game name is also the window title. Scripts can change both with `game.WindowTitle` and `game.WindowIcon`. |
| Splash screen | `show_splash` | on | Shows the "Made with Shade" splash when a compiled game starts. See [Splash screen](#splash-screen). |

**Settings > Compile > Encryption key** is the one compile setting that is not in `project.shade`, because `project.shade` ships in plain text next to every build. See [Encryption key](#encryption-key).

### Splash screen

With **Settings > Project > Splash screen** on (the default), a compiled game opens with a short "Made with Shade" splash: a dark background appears, the Shade logo and wordmark fade in, stay for about 1.7 seconds and fade out, and then the background fades away to show the game. The whole splash takes about 3.6 seconds. Its clock starts once the window is actually showing the splash, so a slow first frame doesn't eat the fade-in, and each frame advances it by at most 1/30 of a second.

- It only runs in compiled games, that is when the game data comes from the packed [game data](#game-data). Studio's Play and `shade_player` run on a project folder never show it.
- It doesn't delay loading. The start scene loads and LoadingService scripts run behind it from the first frame, so the game's own loading screen is already up when the splash fades away.
- A click, key, touch or gamepad button skips to the fade-out once the logo has been fading in for 0.75 seconds.
- While it is up, keyboard, mouse and gamepad input don't reach the game (no `InputBegan`, no GUI clicks). Input comes back once the splash is gone and every key and button has been released, or at most one second later.
- With `LoadingService.DeferWindow` on, the player starts without a window, so the splash waits and starts when the window opens (`game:OpenWindow()`). Popups opened before that never show it.
- It is a Bevy UI layer on the game camera, above every ScreenGui, and is removed completely when it ends. It doesn't take part in GUI hit testing.

Turning the setting off and pressing **Apply** shows a short note asking you to consider supporting Shade on Patreon. It appears once each time you switch the splash off and never blocks the change. **Help > Support Shade on Patreon** opens the same page.

The setting is read from the copy of `project.shade` inside the packed game data, so editing the `project.shade` next to a build doesn't change it. Compile again after changing it.

## What Compile does

1. Checks every `.meta` file (see [Pak groups and DLC](#pak-groups-and-dlc)) and stops with their errors before building anything.
2. Picks the pack key: from `SHADE_PACK_KEY` or the encryption key setting when one is set (see [Encryption key](#encryption-key)), otherwise from `.shade/pack.key`, which it creates with 32 random bytes the first time. The Output says which one it used.
3. Writes a Rust crate to `.shade/build/` that links `shade_player`, `shade_server` and every crate in `extensions/`.
4. Runs `cargo build --bins --target <triple>` on that crate for each platform, with `--release` when the release setting is on.
5. Packages a game folder, and a server folder if enabled, for each platform. For each one the Output reports the game data, for example `Linux game data: 412 file(s) in 14 pak(s), 220.4 MB (2 written, 9.8 MB; 12 reused)`.

The generated crate looks like this:

```toml
[package]
name = "shade_game_build"
version = "0.1.0"
edition = "2024"
publish = false

[workspace]

[[bin]]
name = "game"
path = "src/game.rs"

[[bin]]
name = "server"
path = "src/server.rs"

[dependencies]
shade_player = { path = '/path/to/Shade/crates/shade_player' }
shade_server = { path = '/path/to/Shade/crates/shade_server' }
weather = { path = '/path/to/MyGame/extensions/weather' }

[profile.dev]
opt-level = 1

[profile.dev.package."*"]
opt-level = 3

[profile.release]
lto = "thin"
```

`src/game.rs` links each extension and starts the player with the pack key:

```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use weather as _;

const FIRST: [u8; 32] = [/* 32 numbers */];
const SECOND: [u8; 32] = [/* 32 numbers */];

fn main() {
    shade_player::run_packed(FIRST, SECOND);
}
```

`src/server.rs` is the same without the first line and calls `shade_server::run_packed`. The key is stored as two arrays that are combined with XOR at start-up, so it never appears in the executable as one value. Release builds of the game on Windows have no console window.

## What a build contains

With the default settings, for a project whose game name is `MyGame`:

```
MyGame/build/
  Linux/
    MyGame/
      MyGame                    the game (MyGame.exe on Windows)
      game/
        project.shade
        data.shadepak           the encrypted index of the game data
        paks/
          0001.shadepak         the game data itself, split over pak files
          0002.shadepak
          forest_dlc.shadepak   a named pak group, see Pak groups and DLC
          ...
        environment.shadeenv    only if there are Client or Both values
        .shade/environment.key  only if there are Client or Both values
    MyGameServer/
      MyGameServer              the server (MyGameServer.exe on Windows)
      server/
        project.shade
        data.shadepak
        paks/
        environment.shadeenv    only if there are Server or Both values
        .shade/environment.key  only with "Ship environment key with server"
  Windows/
    ...
```

Each compile replaces the game and server folders for the platforms it builds. Paks whose content did not change are carried over from the previous build (see [Small updates](#small-updates)). A running build reads everything from the game data and does not create project folders such as `scripts/` or `assets/` next to it.

### Game data

The game data holds the project's data, encrypted:

| Game pack | Server pack |
| --- | --- |
| `project.shade` | `project.shade` |
| `shared.shadeshared` | `shared.shadeshared` |
| every scene in `scenes/` | `server.shadeserver` |
| everything in `assets/` | everything in `assets/` |
| everything in `scripts/` except `scripts/Server/` | `scripts/Server/`, `scripts/Shared/` and files directly in `scripts/` |
| `.luau` files in the `DefaultPath` folders of scene services, GameModuleService and LoadingService | `.luau` files in the `DefaultPath` folders of ServerScriptService and GameModuleService |

- `.luau` files are compiled to Luau bytecode. A script with a syntax error stops the compile.
- Scenes, `shared.shadeshared` and `server.shadeserver` are converted to the [binary format](project-files.md#json-and-the-binary-format).
- Files and folders whose names start with `.` are skipped, so `.meta` files are never packed.
- A `DefaultPath` folder (or SyncFolder) that belongs to the other build is left out, even when it sits inside `scripts/` or inside another `DefaultPath` folder.
- `project.shade` is packed as it is. A running build reads its settings from the packed copy; the plain copy next to `data.shadepak` only marks the folder as a game.
- Nothing else from the project folder is packed.

#### Index and paks

The data is split over several files:

- `data.shadepak` is only the index: the list of paks and, for each packed file, which pak holds it and where. It starts with the magic bytes `SHPK` (format version 2) and is encrypted as a whole.
- `paks/*.shadepak` hold the files themselves. Numbered paks (`0001.shadepak`, …) come from the size tiers below; named ones come from [pak groups](#pak-groups-and-dlc). Each pak starts with the magic bytes `SHPA`, a format version and a 32-byte content id, followed by its files in path order.

Each file is LZ4 compressed and encrypted with ChaCha20-Poly1305 under the pack key, with the file's path as associated data. A build only opens game data made with its own key; any other key fails with `the pack key does not match this build`. When the game data is mounted, every engine read of project data goes through it.

A running game reads only the index when it starts, and checks that every required pak file exists (a file-system lookup, nothing is read). It opens a pak only when something needs a file in it, reads just that file, and never scans, checks or loads the other paks. Nothing is kept in memory beyond the index. If a required pak is missing, the game doesn't start: `Game data is incomplete: paks/0003.shadepak is missing. Verify the game files.` Older builds with all data inside one `data.shadepak` (format version 1) still open.

#### Paks and sizes

Files outside pak groups are grouped by size:

| Tier | File size | Pak size |
| --- | --- | --- |
| Small | under 256 KB | many files per pak, up to 8 MB |
| Medium | 256 KB to 16 MB | several files per pak, up to 32 MB |
| Large | 16 MB or more | one file per pak |

Files under `assets/` and everything else (scripts, scenes, settings, classes) never share a pak, so a release that only changes scripts or the version in `project.shade` doesn't touch the asset paks. Within a tier, new paks are filled in path order, so files from the same folder end up together.

#### Small updates

Encryption is deterministic: a file's nonce comes from the key, its path and its compressed bytes. The same content therefore produces the same bytes on every compile, and an unchanged project produces byte-identical paks and index. Updating a game only has to ship the files that differ:

- A file whose content didn't change stays where it is.
- A changed file keeps its place in its pak when it stays in the same tier and the pak stays under 1.25 times its size limit. Only that pak is rewritten.
- New files, and changed files that no longer fit, go into new paks. Pak numbers are never reused.
- A deleted file leaves its pak, which is rewritten. A pak left empty disappears.
- The index changes whenever anything changes.

So changing one texture rewrites one pak and the index, and adding a model adds one small pak. There is no automatic compaction: over many releases, small new paks accumulate. Deleting the layout cache (below) lays everything out from scratch, which compacts the paks but makes the next update one large download.

Compile doesn't encrypt paks again when their content didn't change. It hard-links (or copies) them from the previous build of the same platform, or from another platform's build, after checking each candidate's length and content id; only the header is read. If no earlier pak matches, it is written again, with the same bytes.

#### Layout cache

Compile remembers where every file went in `.shade/pak-layout/game.shadecache` and `.shade/pak-layout/server.shadecache` (JSON, one per build role, shared by all platforms). They record:

- the next pak number;
- each pak's tier, group name, whether it is required, its files, content id and length;
- each file's pak, size, content hash, offset, length and nonce, and for files read from disk their size and modification time, so files that didn't change are not read and hashed again;
- a fingerprint of the key (not the key), so a key change rewrites every pak.

The cache is written only after the game data was written successfully. Keep it with the project's other local files, on the machine that makes releases. If it is missing or unreadable, Compile plans a fresh layout: the game still works, but the next update replaces every numbered pak. To make two machines produce the same paks, give them the same encryption key and the same cache file.

### Pak groups and DLC

A file named `.meta` in any folder under `assets/` makes that folder a pak group: every asset in it and its subfolders goes into one pak, whatever the sizes. The size tiers only apply to assets outside groups. Use groups for DLC, or to keep a level's assets together.

```json
{ "name": "forest_dlc", "required": false }
```

| Key | Default | Meaning |
| --- | --- | --- |
| `name` | from the folder path | The pak file is `paks/<name>.shadepak`. Letters, digits, `_` and `-`, at most 64 characters, not only digits (numbered paks use those), not a Windows device name such as `CON` or `COM1`, and unique in the build (ignoring case). Without a name, the folder path is used: `assets/levels/forest` becomes `assets-levels-forest`. |
| `required` | `true`, or the enclosing group's value | Whether the game needs the pak to start. A game without a required pak doesn't start; an optional pak may be missing. |

- An empty `.meta` file is a group with the defaults.
- A `.meta` file in a subfolder of a group starts its own group. It takes the enclosing group's `required` unless it sets its own, so the folders inside an optional DLC stay optional.
- `.meta` files are never packed. They also work in an extension crate's `assets/` folder.
- Other keys, invalid JSON and clashing names stop the compile. The errors name the `.meta` file and line, for example `assets/dlc/forest/.meta:3: not a valid .meta file: unknown field ...`.
- A group pak is rewritten only when one of its files changes. Changing only `required` changes only the index. Moving an asset into or out of a group moves it between paks; renaming a group makes a new pak.

#### Optional content

When an optional pak is missing, the game runs without it: its assets don't exist (`AssetService:IsAsset` is `false`, folder listings leave them out), and reading one fails with `Asset dlc/forest/forest.json is in paks/forest_dlc.shadepak, which is not installed`. A pak installed while the game runs (Steam can do this for DLC) is noticed within a second.

Put a small marker file in the DLC folder and check it before showing the content:

```text
assets/
  dlc/
    forest/
      .meta            { "name": "forest_dlc", "required": false }
      forest.json      { "levels": ["Clearing", "Canopy"] }
      trees/...
  levels/
    castle/
      .meta            { "name": "castle" }
      ...
```

```lua
local AssetService = game:GetService("AssetService")
local HttpService = game:GetService("HttpService")

if AssetService:IsAsset("dlc/forest/forest.json") then
	local forest = HttpService:JSONDecode(AssetService:ReadAsync("dlc/forest/forest.json"))
	print("Forest DLC levels:", #forest.levels)
end

for _, pak in AssetService:GetPaks() do
	if not pak.Required then
		print(pak.Name, if pak.Installed then "installed" else "not installed")
	end
end
```

Ship optional paks separately, for example as Steam DLC depots that each hold one `paks/<name>.shadepak`. The index (`data.shadepak`) always lists every pak, so a game build knows about all of its DLC. In Studio and other unpacked projects there are no paks: `IsAsset` checks the file under `assets/`, `GetPaks` returns an empty list and `IsPakInstalled` returns `false`.

### Encryption key

**Settings > Compile > Encryption key** sets a string that the pack key is derived from, so the game data of every build is encrypted with a key you choose instead of the project's random `.shade/pack.key`.

- The field is masked; tick **Show** to see it. **Apply** saves it in `.shade/pack-key.txt`, never in `project.shade`, which ships in plain text next to every build. Saving it adds `.shade/` to `.gitignore`. Leading and trailing spaces are ignored.
- Empty means the random per-project key in `.shade/pack.key`.
- The environment variable `SHADE_PACK_KEY` overrides both, for build servers and CI.
- Studio turns the string into the 32-byte key with Argon2id (64 MB, 3 passes, fixed salt). The game never runs this step: Compile embeds the derived key in the executable, as described in [What Compile does](#what-compile-does).
- Changing the key changes every byte of the game data, so players download all of it again with the next update.
- Teammates who compile must enter the same key to produce identical game data. With the random key, every machine has its own key.
- Don't use a password you use anywhere else.

The key has to live inside the game executable, because the game must decrypt its own data. Encryption stops generic unpacking tools and casual copying of models, textures and scripts, but not a determined reverse engineer who extracts the key from the executable.

### Environment values

Values from [Settings > Environment](studio.md#settings) are split by scope:

- The game gets the `Client` and `Both` values, together with the key, because the game must decrypt them. Treat these values as public.
- The server gets the `Server` and `Both` values. It only gets the key when **Ship environment key with server** is on. Anyone with that server build can then decrypt them.

Instead of shipping the key, set `SHADE_ENVIRONMENT_KEY` to the hex key (the contents of `.shade/environment.key`) on the machine that runs the server. The variable takes priority over the key file.

## Running a build

Run the game executable. With no argument it opens the `game/` folder next to itself. To open another folder, pass it as the first argument.

```bash
./MyGame
```

Run the server the same way. It opens the `server/` folder next to itself and listens on `0.0.0.0:7777` unless you pass `--bind`.

```bash
SHADE_ENVIRONMENT_KEY=<hex key> ./MyGameServer --bind 0.0.0.0:7777
```

The game connects to the address in `NetworkingService.ServerAddress` when a scene loads. Set it in the scene, for example to `play.example.com:7777`; [ConnectionService](connections.md) scripts read the same address with `ConnectionService:GetServerAddress()`. See [Server-side code](server.md).

## Running a project from source

`shade_player` and `shade_server` can also run a project folder directly, without compiling it:

```bash
cargo run -p shade_player -- MyGame
cargo run -p shade_server -- MyGame --bind 0.0.0.0:7777
```

| | `shade_player` | `shade_server` |
| --- | --- | --- |
| First argument | Project folder. Default: `game/` next to the executable if it has a `project.shade`, else the current folder. | Project folder. Default: `server/` next to the executable if it has a `project.shade`, else the current folder. |
| Options | `--capture` and its options, see [Recording a video](#recording-a-video) | `--bind <address:port>`, default `0.0.0.0:7777` |
| Window | 1280 by 720, titled with the project name | none |
| What runs | The start scene and GameScriptService, with physics on | ServerScriptService and the shared modules, 60 ticks per second |
| Stops | When the window closes or a script calls `RunService:Shutdown()` | On Ctrl+C or when a script calls `RunService:Shutdown()` |
| Data stores | `datastore/` in the project folder | `datastore/` in the project folder |

Both write `types.d.luau` into the project when they start. The plain `shade_player` and `shade_server` binaries have no pack key, so they cannot open compiled game data. Only the executables Compile produces can.

The player applies RunService window settings such as `WindowMode` and `RenderScale`. Studio does not.

### Recording a video

`shade_player` can render a project offline, frame by frame, for trailers and showcase videos:

```bash
mkfifo frames.rgba
ffmpeg -f rawvideo -pix_fmt rgba -s 1920x1080 -r 60 -i frames.rgba -c:v libx264 -crf 18 -pix_fmt yuv420p video.mp4 &
cargo run --release -p shade_player -- MyGame --capture frames.rgba --duration 30
```

| Option | Default | Meaning |
| --- | --- | --- |
| `--capture <target>` | | Turns recording on. A folder (an existing one, a path ending in `/`, or a new path without an extension) gets numbered PNGs, `frame_000000.png` and up. `-` writes raw RGBA frames to standard output. Any other path is opened as a file and gets raw RGBA frames, so a named pipe streams them straight into ffmpeg. |
| `--duration <seconds>` | required | Length of the recording. The player writes `duration × fps` frames, then exits. |
| `--fps <n>` | `60` | Frames per second of game time. |
| `--size <width>x<height>` | `1920x1080` | Window and frame size. The window opens borderless at that size with a scale factor of 1; if the system makes it smaller, frames are scaled to the requested size. |
| `--warmup <frames>` | `60` | Frames to render with time stopped before the first recorded frame, so textures, meshes and shaders that load in the background are ready. |

Recording runs on game time, not the wall clock. Each recorded frame advances the game by exactly 1/fps seconds, however long the frame took to render, so a slow scene still gives a smooth video. Physics, animations, tweens, trails, the day cycle, videos, shader `time`, `RunService` events and the scheduler (`task.wait`, `task.delay`) all follow game time. Time stands still while a scene loads, before the first frame is recorded and while the writer catches up, and nothing is recorded then. VSync, `MaxFrameRate` and the RunService window settings are ignored while recording. Sound still plays on the audio device but isn't recorded; add music or sound to the video afterwards. A VideoFrame follows game time instead of its sound's clock.

## Project extensions

A project extension is a Rust crate in `extensions/<crate>/`. It can add classes (such as a service), enums, Luau methods, Bevy systems and network handlers. Compile links every folder in `extensions/` that has a `Cargo.toml`. Ready-made extensions can be installed from **Project > Packages…**; see [Packages](packages.md).

Compile links project extensions into compiled games and servers. The Studio you download doesn't contain them, so to edit with them use **Project > Reload Extensions** (Ctrl+Shift+R). Studio writes a small crate to `.shade/studio/` that links Studio and every crate in `extensions/`, builds it with cargo in the background (the first build takes a few minutes), and restarts into it. Unsaved changes, the camera, the selection and the layout carry over, and nothing is saved for you. Run it again after changing an extension's Rust code; if nothing changed, it says so and doesn't build. See [Reloading extensions in Studio](extensions.md#reloading-extensions-in-studio) for the details and the auto-reload setting, and [Runtime files](extensions.md#runtime-files) and [Assets](extensions.md#assets) for DLLs and files a crate ships.

In that Studio, classes your extensions register appear in **Insert** and the Explorer, can be saved in scenes and work in Play. A class gets its parent class's icon (a `Sound` subclass shows a speaker), or a puzzle-piece icon if it inherits straight from `Instance`. The Project menu lists any extension crates the running Studio hasn't loaded, so you know when to build again after adding one.

To bundle an extension with Studio for every project, add it as a dependency of `crates/shade_extensions` in the engine source, reference it from `crates/shade_extensions/src/lib.rs` (as `pub use shade_tween;` does), and rebuild Studio.

### Creating one

Use **Project > New Extension…** or **+ New Extension** in the Assets panel, and enter a name that starts with a letter. For the name `Weather`, Studio creates:

```
extensions/weather/
  Cargo.toml
  src/lib.rs
```

and opens `src/lib.rs`. The crate name is the name in lower case with other characters turned into `_`. The class name is the name in CamelCase plus `Service`.

`Cargo.toml`:

```toml
[package]
name = "weather"
version = "0.1.0"
edition = "2024"

[dependencies]
shade_core = { path = '/path/to/Shade/crates/shade_core' }
```

`src/lib.rs`:

```rust
use shade_core::extension::ShadeExtension;
use shade_core::instance::classes::{SERVICE_INSTANCE, no_state_box};
use shade_core::instance::{ClassDescriptor, ClassMeta, Instance, ServiceScope};
use shade_core::mlua::{Function, Lua};

pub static WEATHER_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "WeatherService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("*").scope(ServiceScope::Both).hidden(),
    properties: &[],
    new_state: no_state_box,
};

pub struct WeatherExtension;

impl ShadeExtension for WeatherExtension {
    fn name(&self) -> &'static str {
        "weather"
    }

    fn classes(&self) -> Vec<&'static ClassDescriptor> {
        vec![&WEATHER_SERVICE]
    }

    fn lua_methods(&self, lua: &Lua, class: &'static ClassDescriptor) -> shade_core::mlua::Result<Vec<(&'static str, Function)>> {
        if !std::ptr::eq(class, &WEATHER_SERVICE) {
            return Ok(Vec::new());
        }
        let hello = lua.create_function(|_, (_, name): (Instance, String)| Ok(format!("Hello, {name}!")))?;
        Ok(vec![("Hello", hello)])
    }
}

shade_core::shade_extension!(WeatherExtension);

shade_core::luau_types!(shade_core::typedefs::TypeSection::ClassMembers("WeatherService"), 0, r#"
function Hello(self, name: string): string
"#);
```

Studio's template passes an emoji to `ClassMeta::new`; it is shown as `"*"` here. Studio draws its own icons by class name and does not show this string.

The service exists in every scene and on the server (`ServiceScope::Both`) and is hidden from the Explorer. In a compiled game, a script uses it like this:

```lua
local Weather = game:GetService("WeatherService")

print(Weather:Hello("world"))
```

### The ShadeExtension trait

Only `name` is required. The other methods have empty defaults.

| Method | Use it to |
| --- | --- |
| `name` | Give the extension a unique name. An extension with a name that is already registered is skipped. |
| `classes` | Register class descriptors. |
| `enums` | Register enums. |
| `icons` | Give Studio an SVG icon for each of your classes. See [Class icons](extensions.md#class-icons). |
| `lua_methods` | Add Luau methods to one of your classes. Called once per class. |
| `index` | Answer `instance.Key` lookups that Shade does not resolve itself. It is asked before child names are tried. |
| `setup_runtime` | Set up each Luau runtime, for example to add globals. |
| `setup_network` | Attach to each network hub, on the client and the server. |
| `build` | Add Bevy systems and resources to the app. Not called on the headless server. |
| `transports` | Register network transports, such as Steam. See [Networking](extensions.md#networking). |
| `configure_plugins` | Change Bevy's default plugins before the app is built, for example for VR. Not called on the headless server. |

Extensions can also find out where they run, feed and tap audio, add camera views, capture frames and inject input; see [Extension hooks](extensions.md). `shade_core::shade_extension!(MyExtension)` registers the extension at link time, so linking the crate is enough. Add Luau types with `luau_types!`, as described in [Generated types](types.md#types-from-extensions). The bundled `crates/shade_tween` crate is a complete example, and [Example: Steam extension](steam-extension.md) walks through a small one. An extension crate can also ship [Shade Script](shade-script.md#shade-script-in-extensions) (`.class` and `.enum` files with Luau units) in its `classes/` folder. Extension code must follow the engine's rules: no blocking, no engine locks held while calling Lua, and Lua only resumed by the scheduler. See [Engine](engine.md#the-scheduler).

## Cross-compiling for Windows

Shade builds for `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-gnu`. To build Windows games on Linux, add the target and install MinGW-w64:

```bash
rustup target add x86_64-pc-windows-gnu
```

Install the MinGW-w64 GCC toolchain with your system's package manager. It provides the `x86_64-w64-mingw32-gcc` linker that Rust uses for this target, and the `x86_64-w64-mingw32-g++` compiler for the engine's C++ code:

| Distribution | Command |
| --- | --- |
| Debian, Ubuntu, Mint | `sudo apt install mingw-w64` |
| Arch, Manjaro, CachyOS | `sudo pacman -S --needed mingw-w64-gcc` |
| Fedora | `sudo dnf install mingw64-gcc mingw64-gcc-c++ mingw64-winpthreads-static` |
| openSUSE | `sudo zypper install mingw64-cross-gcc mingw64-cross-gcc-c++` |

Then tick **Windows** in Settings > Compile, or use **Compile To… > Windows**.

To build Studio, the player and the server themselves for Windows:

```bash
cargo build --workspace --target x86_64-pc-windows-gnu
```

This builds everything from scratch for the new target, so it is slow.

## Shared-library builds

Settings > Compile can build the game or the server as a `.dll`/`.so` that a C#, JavaScript or Python program loads, instead of an executable. See [Hosting builds](hosting.md).
