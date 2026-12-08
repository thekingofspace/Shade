# Getting started

This page lists what Shade needs, then shows how to install Shade Studio (or build it from source), open a project, write a first Script and ModuleScript, and run them with Play.

## Requirements

Shade Studio runs on 64-bit Linux and Windows. Studio compiles games, and rebuilds itself for [project extensions](building.md#project-extensions), by running Rust's `cargo` on the engine source. Every machine that compiles games therefore needs a Rust toolchain and a C compiler. Players don't need any of this: a compiled game runs on its own.

| | Linux | Windows |
| --- | --- | --- |
| Rust | Stable Rust with `cargo` and `rustc`, installed with [rustup](https://rustup.rs). | Stable Rust with `cargo` for `x86_64-pc-windows-gnu`, the target Shade builds Windows games for. |
| C/C++ compiler | `cc` and `c++` (GCC or Clang). Some engine crates, such as the Luau VM, are C++. | MinGW-w64 `gcc` and `g++`, which the `x86_64-pc-windows-gnu` toolchain needs. |
| System libraries | `pkg-config` and the development packages Bevy needs (ALSA, udev, X11, Wayland, xkbcommon). | None. |
| Windows builds (optional) | The `x86_64-pc-windows-gnu` Rust target and the MinGW-w64 cross compiler. See [Cross-compiling for Windows](building.md#cross-compiling-for-windows). | Built-in. |

The [installer](#with-the-installer) checks all of this. It can install Rust for you, and it shows the command for anything else that is missing.

### Rust

The installer's **Install Rust (rustup + cargo)** option, `shade_installer --install-rust` and the [install scripts](#with-a-script) download `rustup-init`, check its SHA-256 and run it. To install Rust yourself instead:

- Linux: `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal`, or follow [rustup.rs](https://rustup.rs).
- Windows: download [rustup-init.exe for x86_64-pc-windows-gnu](https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-gnu/rustup-init.exe) and run `rustup-init.exe -y --default-host x86_64-pc-windows-gnu --profile minimal`.
- If you already use Rust's MSVC toolchain on Windows, add the target instead: `rustup target add x86_64-pc-windows-gnu`. Build scripts still compile with MSVC, so keep the Visual Studio Build Tools your MSVC Rust uses.

Studio looks for `cargo` in the `CARGO` environment variable, then on `PATH`, then in `~/.cargo/bin` (`%USERPROFILE%\.cargo\bin` on Windows, or `$CARGO_HOME/bin`), so a fresh rustup install works without restarting your session. If Compile can't find cargo, it says so and points here.

### C compiler and system libraries (Linux)

One command installs the compiler, `pkg-config` and Bevy's libraries:

| Distribution | Command |
| --- | --- |
| Debian, Ubuntu, Mint | `sudo apt install build-essential pkg-config libx11-dev libasound2-dev libudev-dev libxkbcommon-x11-0 libwayland-dev libxkbcommon-dev` |
| Arch, Manjaro, CachyOS | `sudo pacman -S --needed base-devel pkgconf libx11 alsa-lib systemd-libs libxcursor libxrandr libxi wayland libxkbcommon` |
| Fedora | `sudo dnf install gcc gcc-c++ pkgconf-pkg-config libX11-devel alsa-lib-devel systemd-devel wayland-devel libxkbcommon-devel` |
| openSUSE | `sudo zypper install gcc gcc-c++ pkg-config libX11-devel alsa-lib-devel libudev-devel wayland-devel libxkbcommon-devel` |

The installer never runs these itself, because they need root.

### MinGW-w64 (Windows)

1. Install [MSYS2](https://www.msys2.org).
2. Open the **MSYS2 MINGW64** shell and run `pacman -S --needed mingw-w64-x86_64-gcc`.
3. Add `C:\msys64\mingw64\bin` to your `PATH`.

When `gcc` isn't on `PATH`, Studio adds `C:\msys64\mingw64\bin` (or `C:\mingw64\bin`) to the `PATH` it gives cargo if `gcc.exe` is there. Any other MinGW-w64 GCC on `PATH` works too.

## Install

The Shade installer downloads the latest release from [GitHub](https://github.com/thekingofspace/Shade/releases), checks it and installs the parts you pick:

| Component | What it is |
| --- | --- |
| **Shade Studio** | Studio, the player, the server and the engine source at the same version (Studio compiles games from it), plus shortcuts. |
| **shade-sar** | The `shade-sar` command, which builds `.sar` mod archives from a folder without Studio. See [shade-sar](#shade-sar). |
| **Rust** | rustup and cargo, which Studio needs to compile games. See [Rust](#rust). |

Pick any combination: a modder can install only shade-sar, with no Studio and no engine source.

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
  - a folder with Shade in it lists what is installed there and switches the window to [managing that install](#managing-an-install);
  - a folder with other files in it needs **Install into this folder anyway** ticked first, or **Use a Shade subfolder**;
  - a folder that already has a `bin`, `cli` or `source` folder of its own, a file, or a folder you can't write to is refused.
- **Components**, each with a checkbox and a short description:
  - **Shade Studio**, ticked at first.
  - **Also install shade-sar (mod builder for the command line)**, not ticked at first. It is greyed out while the latest release has no shade-sar download.
  - **Install Rust (rustup + cargo)**: ticked when Shade Studio is ticked and no working `cargo` was found (on `PATH` or in `~/.cargo/bin`), greyed out when Rust is already set up. Below it, **Also needed to compile games** lists the C compiler and system libraries (Linux) or MinGW-w64 (Windows), and on Linux the optional pieces for Windows builds, each with the command that installs it and a **Copy** button. See [Requirements](#requirements).
- **Shortcuts** (with Shade Studio ticked): **Desktop**, **App menu** (Linux) or **Start menu** (Windows), and on Linux the `shade-studio` terminal command.

**Install** applies the selection. For Shade Studio it downloads the archive for your system, checks its SHA-256 against the release's `SHA256SUMS`, puts the programs in `<folder>/bin` and the engine source in `<folder>/source` (with git when it is installed, otherwise the release's source archive), adds the shortcuts and records the version. For shade-sar it downloads `shade-sar-linux-x64` or `shade-sar-windows-x64.exe`, checks it the same way and puts it on the command line. A progress bar shows each step, and **Details** lists them. With nothing ticked the button says **Nothing selected**.

With **Install Rust** ticked, Install then sets up Rust:

- Without rustup, it downloads `rustup-init` for `x86_64-unknown-linux-gnu` (`rustup-init.exe` for `x86_64-pc-windows-gnu` on Windows) from `static.rust-lang.org` over HTTPS, checks it against the published `rustup-init.sha256`, and runs `rustup-init -y --profile minimal --default-toolchain stable` (plus `--default-host x86_64-pc-windows-gnu` on Windows). rustup puts Rust in `~/.cargo` and `~/.rustup` (`CARGO_HOME` and `RUSTUP_HOME` if set) and adds `~/.cargo/bin` to `PATH`. If one of those folders already exists, it passes `--no-modify-path` so the undo below never touches your shell profile.
- With rustup but no working toolchain, it runs `rustup toolchain install stable --profile minimal` and `rustup default stable` (`stable-x86_64-pc-windows-gnu` on Windows).
- With Rust but without the target Shade builds for (the MSVC toolchain on Windows), it runs `rustup target add x86_64-pc-windows-gnu`.

rustup's output appears in **Details**. **Cancel**, or a failure, removes what the unfinished Rust install added (with `rustup self uninstall` for a fresh install) and keeps everything that was there before. When the installer made a fresh Rust install (no `~/.cargo` or `~/.rustup` before), it notes that in `rust.json` in its settings folder, so that Rust, and only that one, can be removed again with Shade.

If Shade Studio is already installed somewhere else and you install it into another folder, the installer asks whether to **move** it (install into the new folder, then remove the old one, keeping the engine's build cache and taking shade-sar along) or **keep** it and install a second copy. Either way the shortcuts point to the new folder, and the installer remembers it for next time.

When a newer installer than the one you are running is out, the window says so and links to it.

### Managing an install

When the chosen folder already holds Shade, the window lists each component with its state and buttons:

| Component | Shows | Buttons |
| --- | --- | --- |
| Shade Studio | The installed version, and the newer one when there is one. | **Update to …** or **Reinstall**, **Remove…**, or **Install** when it isn't installed. |
| shade-sar | The installed version, and the newer one when there is one. | **Update to …** or **Reinstall**, **Remove…**, or **Install** when it isn't installed. |
| Rust | The cargo version, whether Shade installed it, and whether `rustup check` reports an update. | **Install** when Rust isn't set up, **Update** or **Check for updates** (`rustup update` for the stable toolchain) when rustup manages it, **Remove…** only when Shade installed it. |

Below the list:

- **Update all** updates every installed component that has an update: Shade Studio (which brings shade-sar along), shade-sar on its own, and the Rust that Shade installed. A Rust you installed yourself is never updated by **Update all**; use its own **Update** button.
- **Launch Studio** opens Studio.
- **Uninstall everything…** removes Shade Studio, the engine source, shade-sar, the shortcuts and the `shade-studio` and `shade-sar` commands. When Shade installed Rust, a checkbox (ticked) also removes that Rust with `rustup self uninstall`. A Rust that was there before Shade is never removed.

Every removal asks first. Removing Shade Studio keeps shade-sar working and the other way round; removing the last component removes the install folder too. Progress and errors appear in the window, with the steps under **Details**. The **Shortcuts** row stays visible while Shade Studio is installed, and **Apply** updates the shortcuts after you change the checkboxes.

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

The scripts ask about each component that isn't installed yet:

1. **Install Shade Studio?** (default yes)
2. **Also install shade-sar?** (default no)
3. **Install Rust?**, only when no working Rust was found (default yes when Shade Studio was picked, else no).

Components that are already installed are updated without asking. With no terminal to ask in, they install Shade Studio, leave shade-sar out, and install Rust only when it is missing and Shade Studio is picked. Answer in advance with `SHADE_INSTALL_STUDIO`, `SHADE_INSTALL_SAR` and `SHADE_INSTALL_RUST`, each `1` (install or update it) or `0` (leave it out). Leaving out an installed component keeps it as it is; the scripts never remove anything. With everything left out they say so and change nothing.

```bash
curl -fsSL https://raw.githubusercontent.com/thekingofspace/Shade/master/install/install.sh | SHADE_INSTALL_SAR=1 SHADE_INSTALL_RUST=0 sh
```

```powershell
$env:SHADE_INSTALL_SAR = '1'; irm https://raw.githubusercontent.com/thekingofspace/Shade/master/install/install.ps1 | iex
```

For shade-sar alone (for example on a machine that only builds mods):

```bash
curl -fsSL https://raw.githubusercontent.com/thekingofspace/Shade/master/install/install.sh | SHADE_INSTALL_STUDIO=0 SHADE_INSTALL_SAR=1 sh
```

On Linux, Shade Studio appears in the app menu and on the desktop, and the `shade-studio` command opens it from a terminal. On Windows, it appears in the Start menu and on the desktop. To pin it to the dock, taskbar or Start, right-click it there and choose pin.

The scripts check shade-sar against the release's `SHA256SUMS` (and on Windows also against GitHub's own digest) before installing it, and record it in `install.json` so the installer and Studio keep updating it. At the end they print the command for a missing C compiler and libraries (Linux) or the MinGW-w64 steps (Windows). If Rust or shade-sar can't be installed, the script still installs the rest and says so (`install.sh` then exits with status 1). When `rustup-init` fails on a machine that had no `~/.cargo` and `~/.rustup`, the script removes what it added with `rustup self uninstall`.

### Installer command line

`shade_installer` (the installer, also copied into `<folder>/bin` with Shade Studio) runs without a window when given an action:

| Option | What it does |
| --- | --- |
| `--dir <folder>` | The install folder. Default: the folder the installer last installed to, else the default folder. Without an action, opens the window with this folder filled in. |
| `--install` | Installs the chosen components into the folder; components that are installed are updated. Default components: `studio`, plus `rust` when no working cargo is found. |
| `--components <list>` | The components for `--install`, comma-separated: `studio`, `sar`, `rust`. For example `--components sar` installs only shade-sar, and `--components studio,sar,rust` all three. |
| `--with-sar`, `--no-sar` | Add or leave out shade-sar. `--no-sar` never removes an installed shade-sar; it keeps being updated with Shade Studio. |
| `--install-rust`, `--no-install-rust` | Add or leave out Rust, as described above. With `--update`, `--install-rust` sets Rust up even when Shade is already up to date. Without an action, opens the window with the option ticked. |
| `--update [<component>\|all]` | Updates what is installed: every component when none is named (or with `all`), else only `studio`, `sar` or `rust`. Shortcuts are left as they are. `all` updates Rust only when Shade installed it and rustup reports an update. |
| `--remove <component>` | Removes `studio`, `sar` or `rust`. Removing Shade Studio keeps shade-sar, and the other way round; removing the last one removes the folder. Rust is removed only when Shade installed it. |
| `--install-sar` | Adds shade-sar to an install, from the release of the installed Shade Studio (falling back to the latest release, with a note, when that one has no shade-sar). Same as `--install --components sar`. |
| `--uninstall-sar` | Same as `--remove sar`. |
| `--uninstall` | Removes everything Shade installed in the folder: Shade Studio, the engine source, shade-sar, the shortcuts and commands, and the Rust that Shade installed. |
| `--keep-rust` | With `--uninstall`, keeps the Rust that Shade installed. |
| `--check` | Prints the latest release (and whether it has shade-sar), each component's state in the folder, and which [requirements](#requirements) for compiling games are found or missing. |
| `--no-desktop`, `--no-menu`, `--no-command` | Skip the desktop shortcut, the app or Start menu shortcut, or the `shade-studio` command. |
| `--keep-old` | When installing into a new folder, keep the previous install instead of moving it. |
| `--force` | Reinstall even when the installed version is current. |
| `--yes` | Install into a folder that has other files in it. |
| `--launch` | Open Shade Studio afterwards. |

### shade-sar

`shade-sar` builds `.sar` mod archives from a folder without Studio or the engine source. Releases after 0.2.5 have it as two plain downloads next to the archives, `shade-sar-linux-x64` and `shade-sar-windows-x64.exe`, listed in `SHA256SUMS`. 0.2.5 and older releases don't have it.

Install it with the window's **Also install shade-sar** checkbox or **Install** button, `shade_installer --install-sar` (or `--install --components sar` for shade-sar alone), or the scripts with `SHADE_INSTALL_SAR=1`. Where it goes:

| | Linux | Windows |
| --- | --- | --- |
| Program | `<folder>/bin/shade-sar` | `<folder>\cli\shade-sar.exe` |
| Command | A `shade-sar` link in `~/.local/bin` (`SHADE_COMMAND_DIR`), like `shade-studio`. If that folder isn't on your `PATH`, the installer says so. | `<folder>\cli` is added to your user `PATH` (`HKCU\Environment\Path`, kept as `REG_EXPAND_SZ`, never shortened, never added twice), and running programs are told about the change. |

Open a new terminal afterwards: terminals that were already open keep their old `PATH`.

Updates: with Shade Studio installed, shade-sar follows it. Every Shade Studio install or update (from the installer, the scripts or [Studio](studio.md#updates)) also downloads the shade-sar of the same release and checks it like the archive; a damaged download stops the whole update and keeps the old files. When a release has no shade-sar download, the installed shade-sar is kept and the update says so; the Shade Studio update still goes ahead. A shade-sar installed on its own updates from the latest release that has it (`shade_installer --update sar`, or **Update** in the window).

Remove it with **Remove…** in the window, `shade_installer --remove sar` (or `--uninstall-sar`), or the **Remove** button in Studio's Updates window. Removing it takes away the program, the `shade-sar` link (Linux) or the `PATH` entry (Windows). Uninstalling Shade removes it too.

### Update

- **In Studio**: an installed Studio checks GitHub on startup and tells you when a newer Shade is out. Nothing is downloaded until you choose **Update**; then Studio installs it in the background (shade-sar too, when it is installed) and asks you to restart. **Help > Check for Updates…** checks right away. See [Updates](studio.md#updates).
- **With the installer**: run it; the window opens on the install and shows what can be updated. Press **Update all**, or a component's own **Update** button, or run `shade_installer --update` (`--update studio`, `--update sar` or `--update rust` for one component).
- **With a script**: run the same command again. It updates the installed components.

Updates replace the programs and the engine source and keep your projects and settings. Studio can stay open while the installer updates it; restart it to load the new version.

### Where it goes

| | Linux | Windows |
| --- | --- | --- |
| Install folder (default) | `~/.local/share/shade` | `%LOCALAPPDATA%\Shade` |
| Programs | `<folder>/bin` | `<folder>\bin` |
| shade-sar | `<folder>/bin/shade-sar`, linked as `~/.local/bin/shade-sar` | `<folder>\cli\shade-sar.exe`, with `<folder>\cli` on the user `PATH` |
| Engine source | `<folder>/source` | `<folder>\source` |
| Installed components | `<folder>/install.json` (Shade Studio and shade-sar with their versions) and `<folder>/version` (Shade Studio's version) | the same |
| Shortcuts | `~/.local/share/applications/shade-studio.desktop`, the desktop, `~/.local/bin/shade-studio` | Start menu, the desktop (`Shade Studio.lnk`) |
| The folder the installer remembers | `~/.config/shade-installer/install.json` | `%APPDATA%\ShadeInstaller\install.json` |
| A Rust that Shade installed | `~/.config/shade-installer/rust.json` | `%APPDATA%\ShadeInstaller\rust.json` |

An `install.json` from before shade-sar existed (no `studio` or `sar` fields) means Shade Studio alone.

Downloads are unpacked in `<folder>/.staging` and replaced files wait in `<folder>/.trash`; both are removed when the install or update finishes (on Windows, files of a program that is still running are removed the next time Studio or the installer starts).

### Uninstall

Run the installer, pick the install folder and press **Uninstall everything…** (or **Remove…** next to one component), or run `shade_installer --uninstall --dir <folder>` (`--remove studio`, `--remove sar` or `--remove rust` for one). It removes the programs, the engine source, shade-sar, and the shortcuts and commands that point to that folder, and the Rust that Shade installed unless you untick it or pass `--keep-rust`.

Without the installer, on Linux:

```bash
rm -rf ~/.local/share/shade ~/.local/bin/shade-studio ~/.local/bin/shade-sar ~/.local/share/applications/shade-studio.desktop ~/.local/share/icons/hicolor/256x256/apps/shade-studio.png "$(xdg-user-dir DESKTOP 2>/dev/null || echo ~/Desktop)/shade-studio.desktop"
```

On Windows:

```powershell
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\Shade", "$([Environment]::GetFolderPath('Desktop'))\Shade Studio.lnk", "$([Environment]::GetFolderPath('Programs'))\Shade Studio.lnk"
```

then remove `%LOCALAPPDATA%\Shade\cli` from your user `PATH` (**Settings > System > About > Advanced system settings > Environment Variables**).

Projects and Studio's settings are not removed. A Rust you installed yourself is never removed; to remove it, run `rustup self uninstall`.

### Testing the installer and updates

Every location can be overridden with an environment variable, so installs and updates can be tried without touching a real install:

| Variable | Overrides |
| --- | --- |
| `SHADE_INSTALL_DIR` | The default install folder. The install scripts read it too. |
| `SHADE_INSTALLER_CONFIG` | The folder of the installer's own `install.json` and `rust.json`. The install scripts read it too. |
| `SHADE_DESKTOP_DIR`, `SHADE_MENU_DIR` | Where desktop and app/Start menu shortcuts go. A desktop folder set this way is created if missing. The install scripts read them too. |
| `SHADE_ICONS_DIR`, `SHADE_COMMAND_DIR` | Linux: the icon folder and the folder of the `shade-studio` and `shade-sar` links. The install script reads them too. |
| `SHADE_PATH_FILE` | A text file used instead of the user `PATH` in the registry: shade-sar's folder is added to and removed from it, and the registry is left alone. `install.ps1` reads it too. |
| `SHADE_INSTALL_STUDIO`, `SHADE_INSTALL_SAR`, `SHADE_INSTALL_RUST` | The scripts' answers: `1` or `0`. |
| `SHADE_UPDATE_API`, `SHADE_UPDATE_WEB`, `SHADE_UPDATE_REPO` | The GitHub API base (`https://api.github.com`), the web base used for the source (`https://github.com`) and the repository (`thekingofspace/Shade`). Point them at a local server that serves `repos/<repo>/releases/latest` (and `repos/<repo>/releases/tags/<tag>`) to test a fake release. The install scripts read them too. |
| `SHADE_UPDATE_NO_GIT` | Fetch the engine source as an archive even when git is installed. The install scripts read it too. |
| `SHADE_RUSTUP_DIST` | The base URL `rustup-init` is downloaded from (`https://static.rust-lang.org/rustup/dist`), followed by `/<host triple>/rustup-init[.exe]` and `.sha256`. The installer refuses anything but HTTPS, except for `localhost` and `127.0.0.1`. The install scripts read it too. |
| `CARGO_HOME`, `RUSTUP_HOME` | Where Rust is found and installed, as with rustup itself. |

## Build from source

To work on the engine itself, build Studio from the source instead.

### What you need

- Everything in [Requirements](#requirements): stable Rust with cargo (the workspace uses Rust edition 2024), a C/C++ compiler, and on Linux `pkg-config` and Bevy's system libraries.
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
| `--screenshot-viewport <file.png>` | The same, but the PNG holds only the 3D viewport, without Studio's panels. |
| `--select <name>` | Selects every instance in the scene with that name. Can be repeated. |
| `--tool <Select\|Move\|Scale\|Rotate>` | Opens the Modelling tab with that tool. |
| `--tab modelling` | Opens the Modelling tab. |
| `--open-shader <path>` | Opens a `.shad` file in the shader graph editor. The path is relative to `assets/`. |
| `--open-sound-graph <path>` | Opens a `.shadsg` file in the sound graph editor. The path is relative to `assets/`. |
| `--animate <path>` | Opens the animation editor with a `.shadanim` file (relative to `assets/`), using the selected Model as the rig. |
| `--write-types <dir>` | Writes `types.d.luau` into that folder and exits. See [Generated types](types.md). |
| `--resume <folder>` | Opens the project from a session snapshot in `.shade/reload/`. Reload Extensions passes it to the rebuilt Studio; you don't need it yourself. See [Reloading extensions](extensions.md#reloading-extensions-in-studio). |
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
local ConnectionService = game:GetService("ConnectionService")

print("Server script started", ConnectionService.IsServer)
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
- [Building games](building.md): compile a standalone game and server. Compiled games open with a short "Made with Shade" splash, which you can turn off in Settings > Project.
