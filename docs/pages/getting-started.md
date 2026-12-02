# Getting started

This page shows how to install Shade Studio (or build it from source), open a project, write a first Script and ModuleScript, and run them with Play.

## Install

The Shade installer downloads the latest release from [GitHub](https://github.com/thekingofspace/Shade/releases), checks it, installs Shade Studio, the player, the server and the engine source at the same version (Studio compiles games from it), and adds shortcuts.

### With the installer

Download the installer for your system. These links always point to the latest release.

| System | Download |
| --- | --- |
| Linux | [shade-installer-linux-x64.tar.gz](https://github.com/thekingofspace/Shade/releases/latest/download/shade-installer-linux-x64.tar.gz) |
| Windows | [shade-installer-windows-x64.exe](https://github.com/thekingofspace/Shade/releases/latest/download/shade-installer-windows-x64.exe) |

On Linux, extract the archive (in the file manager, right-click it and choose **Extract here**), then double-click `shade-installer-linux-x64`. From a terminal:

```bash
tar -xzf shade-installer-linux-x64.tar.gz
./shade-installer-linux-x64
```

The release also has the installer as a bare file, [shade-installer-linux-x64](https://github.com/thekingofspace/Shade/releases/latest/download/shade-installer-linux-x64). A browser download drops its executable flag, so a file manager refuses to start it (KDE calls this a security issue). Mark it executable first: right-click it, choose **Properties > Permissions** and tick **Is executable** (**Allow executing file as program** in GNOME and Plasma 6), or run `chmod +x shade-installer-linux-x64`.

On Windows, run the `.exe`. It isn't signed, so SmartScreen may warn about it: choose **More info > Run anyway**.

The installer window shows:

- **Latest release**: the newest version on GitHub, with its release notes.
- **Install folder**: where Shade goes. Type a path or press **Browse…**. **Default** goes back to `~/.local/share/shade` (Linux) or `%LOCALAPPDATA%\Shade` (Windows). Below the field the installer says what is in the folder:
  - a new or empty folder is fine;
  - a folder with Shade in it shows the installed version, and the button becomes **Update to …** or **Reinstall …**;
  - a folder with other files in it needs **Install into this folder anyway** ticked first, or **Use a Shade subfolder**;
  - a folder that already has a `bin` or `source` folder of its own, a file, or a folder you can't write to is refused.
- **Shortcuts**: **Desktop**, **App menu** (Linux) or **Start menu** (Windows), and on Linux the `shade-studio` terminal command.

**Install** downloads the archive for your system, checks its SHA-256 against the release's `SHA256SUMS`, puts the programs in `<folder>/bin` and the engine source in `<folder>/source` (with git when it is installed, otherwise the release's source archive), adds the shortcuts and records the version. A progress bar shows each step, and **Details** lists them. **Launch Studio** opens Studio when it's done.

If Shade is already installed somewhere else and you choose another folder, the installer asks whether to **move** it (install into the new folder, then remove the old one, keeping the engine's build cache) or **keep** it and install a second copy. Either way the shortcuts point to the new folder, and the installer remembers it for next time.

When a newer installer than the one you are running is out, the window says so and links to it.

### With a script

The scripts do the same without a window, into the default folder.

On Linux, in a terminal:

```bash
curl -fsSL https://raw.githubusercontent.com/thekingofspace/Shade/master/install/install.sh | sh
```

On Windows, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/thekingofspace/Shade/master/install/install.ps1 | iex
```

On Linux, Shade Studio appears in the app menu and on the desktop, and the `shade-studio` command opens it from a terminal. On Windows, it appears in the Start menu and on the desktop. To pin it to the dock, taskbar or Start, right-click it there and choose pin.

### Installer command line

`shade_installer` (the installer, also copied into `<folder>/bin`) runs without a window when given one of `--install`, `--update`, `--uninstall` or `--check`:

| Option | What it does |
| --- | --- |
| `--dir <folder>` | The install folder. Default: the folder the installer last installed to, else the default folder. Without a mode, opens the window with this folder filled in. |
| `--install` | Installs the latest release into the folder, or updates it. |
| `--update` | Updates an existing install when a newer release exists. Shortcuts are left as they are. |
| `--uninstall` | Removes the install and its shortcuts. |
| `--check` | Prints the latest release and the version installed in the folder. |
| `--no-desktop`, `--no-menu`, `--no-command` | Skip the desktop shortcut, the app or Start menu shortcut, or the `shade-studio` command. |
| `--keep-old` | When installing into a new folder, keep the previous install instead of moving it. |
| `--force` | Reinstall even when the installed version is current. |
| `--yes` | Install into a folder that has other files in it. |
| `--launch` | Open Shade Studio afterwards. |

### Update

- **In Studio**: an installed Studio checks GitHub on startup and tells you when a newer Shade is out. Nothing is downloaded until you choose **Update**; then Studio installs it in the background and asks you to restart. **Help > Check for Updates…** checks right away. See [Updates](studio.md#updates).
- **With the installer**: run it and press **Update to …**, or run `shade_installer --update`.
- **With a script**: run the same command again.

Updates replace the programs and the engine source and keep your projects and settings. Studio can stay open while the installer updates it; restart it to load the new version.

### Where it goes

| | Linux | Windows |
| --- | --- | --- |
| Install folder (default) | `~/.local/share/shade` | `%LOCALAPPDATA%\Shade` |
| Programs | `<folder>/bin` | `<folder>\bin` |
| Engine source | `<folder>/source` | `<folder>\source` |
| Installed version | `<folder>/version`, `<folder>/install.json` | the same |
| Shortcuts | `~/.local/share/applications/shade-studio.desktop`, the desktop, `~/.local/bin/shade-studio` | Start menu, the desktop (`Shade Studio.lnk`) |
| The folder the installer remembers | `~/.config/shade-installer/install.json` | `%APPDATA%\ShadeInstaller\install.json` |

Downloads are unpacked in `<folder>/.staging` and replaced files wait in `<folder>/.trash`; both are removed when the install or update finishes (on Windows, files of a program that is still running are removed the next time Studio or the installer starts).

### Uninstall

Run the installer, pick the install folder and press **Uninstall…**, or run `shade_installer --uninstall --dir <folder>`. It removes the programs, the engine source and the shortcuts that point to that folder.

Without the installer, on Linux:

```bash
rm -rf ~/.local/share/shade ~/.local/bin/shade-studio ~/.local/share/applications/shade-studio.desktop ~/.local/share/icons/hicolor/256x256/apps/shade-studio.png "$(xdg-user-dir DESKTOP 2>/dev/null || echo ~/Desktop)/shade-studio.desktop"
```

On Windows:

```powershell
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\Shade", "$([Environment]::GetFolderPath('Desktop'))\Shade Studio.lnk", "$([Environment]::GetFolderPath('Programs'))\Shade Studio.lnk"
```

Projects and Studio's settings are not removed.

### Testing the installer and updates

Every location can be overridden with an environment variable, so installs and updates can be tried without touching a real install:

| Variable | Overrides |
| --- | --- |
| `SHADE_INSTALL_DIR` | The default install folder. |
| `SHADE_INSTALLER_CONFIG` | The folder of the installer's own `install.json`. |
| `SHADE_DESKTOP_DIR`, `SHADE_MENU_DIR` | Where desktop and app/Start menu shortcuts go. A desktop folder set this way is created if missing. |
| `SHADE_ICONS_DIR`, `SHADE_COMMAND_DIR` | Linux: the icon folder and the folder of the `shade-studio` link. |
| `SHADE_UPDATE_API`, `SHADE_UPDATE_WEB`, `SHADE_UPDATE_REPO` | The GitHub API base (`https://api.github.com`), the web base used for the source (`https://github.com`) and the repository (`thekingofspace/Shade`). Point them at a local server that serves `repos/<repo>/releases/latest` to test a fake release. |
| `SHADE_UPDATE_NO_GIT` | Fetch the engine source as an archive even when git is installed. |

## Build from source

To work on the engine itself, build Studio from the source instead.

### What you need

- A stable Rust toolchain installed with `rustup`. The workspace uses Rust edition 2024.
- On Linux, the system libraries Bevy needs (the ALSA and udev development packages).
- The Shade source tree. Studio compiles games from this source later, so keep it on disk.

### Build and run Studio

From the root of the Shade source tree:

```bash
cargo run -p shade_studio
```

The first build takes a while. Later builds are incremental. For a faster Studio, build it in release mode:

```bash
cargo run -p shade_studio --release
```

To open a project straight away, pass its folder after `--`:

```bash
cargo run -p shade_studio -- MyGame
```

If the folder has no `project.shade`, Studio creates a new project there, named after the folder.

#### Command-line options

| Option | What it does |
| --- | --- |
| `<project dir>` | Opens that project instead of the home screen. |
| `--play` | Starts Play as soon as the project is open. |
| `--screenshot <file.png>` | Waits about 420 frames, saves a PNG of the window, then exits. The saved window size is not used or changed. |
| `--select <name>` | Selects every instance in the scene with that name. Can be repeated. |
| `--tool <Select\|Move\|Scale\|Rotate>` | Opens the Modelling tab with that tool. |
| `--tab modelling` | Opens the Modelling tab. |
| `--open-shader <path>` | Opens a `.shad` file in the shader graph editor. The path is relative to `assets/`. |
| `--open-sound-graph <path>` | Opens a `.shadsg` file in the sound graph editor. The path is relative to `assets/`. |
| `--animate <path>` | Opens the animation editor with a `.shadanim` file (relative to `assets/`), using the selected Model as the rig. |
| `--write-types <dir>` | Writes `types.d.luau` into that folder and exits. See [Generated types](types.md). |
| `ipc <project dir> <action> [json]` | Sends one request to a running Studio. See [Studio IPC](ipc.md). |

## The home screen

Without a project argument, Studio opens the home screen.

- **New Project…** opens a form: the project's name, author, version and icon, the folder to create it in (a folder named after the project is made there; the default location is `Shade Projects` in your home folder), and a template:

  | Template | What you get |
  | --- | --- |
  | Blank | An empty scene with a sky and a camera. |
  | 2D | A side-on platformer drawn with GUI: a 1280×720 stage scaled to fit the window, platforms tagged `Solid`, and a `Platformer` script that runs (A/D or arrows) and jumps (Space, W or Up). |
  | 3D First Person | A floor, crates, a ramp and a `Controller` script: mouse look, WASD, Shift to run, Space to jump. Escape frees the mouse; click to capture it again. |
  | 3D Third Person | The same world with a visible character and an orbiting camera that zooms with the mouse wheel and pulls in when a wall is behind the character. |

  The icon is copied to `assets/` and set as the game icon (Settings > Project > Icon).
- **Open Project…** asks for an existing project folder.
- **Recent Projects** lists up to 20 projects, with each project's icon when it has one. Click a card to open it. The buttons on a card open the project, show its folder, or remove it from the list. Right-click a card for the same actions plus **Copy Path**. A project whose folder is gone shows "Folder not found".

A new project starts with:

```
MyGame/
  project.shade
  scenes/Main.shadescene
  shared.shadeshared
  assets/
  extensions/
  .vscode/settings.json
  types.d.luau
```

`scripts/` appears with the first script that has no `DefaultPath`. Studio adds `sourcemap.json` and `fills.lsp` a moment after the project opens. [Project files](project-files.md) explains each file.

## The Studio window

- The **Explorer** (right) shows three trees: the open scene, **Shared** and **Server**.
- The **Properties** panel (below the Explorer) edits the selected instance.
- The **Assets** panel (left) lists scenes, assets, scripts and extensions.
- The **Output** panel (bottom) shows `print`, `warn` and errors, and has a command bar.
- The viewport is in the middle. Hold the right mouse button to look around, and use W, A, S, D to move, Q and E to go down and up.

[Studio](studio.md) covers every panel and tool.

## Write a first Script

Scripts that run on the client live in **GameScriptService**.

1. Select **GameScriptService** in the Explorer, or select nothing.
2. Open **Insert** in the menu bar, type `Script` to filter the list, and click **Script**. You can also hover a row in the Explorer and press its **+** button.
3. Studio creates the instance and its file, `scripts/Main/Script.luau`, with this content:

   ```lua
   print("Hello from", script.Name)
   ```

4. Double-click the script in the Explorer. Studio opens the file in your system's default program for `.luau` files.

Studio reads script files when you press Play, so edit them in any text editor. For autocomplete and type checking, see [Luau LSP](lsp.md).

A Script inserted somewhere other than GameScriptService does not run on the client. Server scripts go in **ServerScriptService**, under **Server** in the Explorer. A new server Script gets this template:

```lua
local network = game:GetService("NetworkingService")

print("Server script started", network.IsServer)
```

## Write a ModuleScript

ModuleScripts shared by the client and the server live in **GameModuleService**, under **Shared** in the Explorer.

1. Select nothing and insert a **ModuleScript**. It goes into GameModuleService, with the file `scripts/Shared/ModuleScript.luau`.
2. Press F2 and rename it to `Greeter`. Studio renames the file to `scripts/Shared/Greeter.luau` right away.
3. Open the file and replace its content:

   ```lua
   local Greeter = {}

   function Greeter.greet(name: string): string
   	return `Hello from {name}!`
   end

   return Greeter
   ```

4. Use it from your Script:

   ```lua
   local Greeter = require(game:GetService("GameModuleService").Greeter)

   print(Greeter.greet(script.Name))
   ```

Signals use `BindAction` with a name for the binding:

```lua
local RunService = game:GetService("RunService")

RunService.Heartbeat:BindAction("spin", function(deltaTime)
	print("frame took", deltaTime)
end)
```

See [Signals](api/signals.md) and [Globals](api/globals.md) for the full API.

## Press Play

Press **Play** on the Home tab, or F5.

- Studio copies the scene and the Shared tree into a play game and starts its client scripts.
- It also starts a local server on `127.0.0.1` that runs the scripts in ServerScriptService, and connects the client to it.
- Output shows what scripts print. Server lines start with `[Server] `.
- Click the viewport to send keyboard and mouse input to the game. Press Esc to give it back to Studio.

Press **Stop**, F5 again, or Shift+F5 to stop. Play runs on a copy, so changes made while playing are thrown away when you stop.

## Save

Press Ctrl+S or **Save** on the Home tab. Save writes the open scene, `shared.shadeshared`, `server.shadeserver` and the FileStorage models. It also moves script files to match the tree. When you close Studio, switch projects or switch scenes with unsaved changes, Studio asks whether to save.

## Where files live

| What | Where |
| --- | --- |
| Project name, start scene, settings | `project.shade` |
| Each scene | `scenes/<Scene>.shadescene` |
| GameModuleService | `shared.shadeshared` |
| ServerScriptService | `server.shadeserver` |
| Client scripts | `scripts/<Scene>/` |
| Shared modules | `scripts/Shared/` |
| Server scripts | `scripts/Server/` |
| Textures, meshes, sounds, shaders, models | `assets/` |

## Next steps

- [Studio](studio.md): every panel, tool and editor.
- [Project files](project-files.md): file formats and script layout.
- [Engine](engine.md): how the engine works.
- [Services](api/services.md): what each service does.
- [Server-side code](server.md): networking and data stores.
- [Building games](building.md): compile a standalone game and server.
